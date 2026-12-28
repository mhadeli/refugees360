use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, Utc};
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
        fts::{FtsClient, PlanSummary},
        gdelt::GdeltClient,
        hapi::HapiClient,
        unhcr::{UnhcrClient, UnhcrQuery},
        worldbank::WorldBankClient,
    },
    db::{Database, countries::name_for_iso3},
    error::{AppError, AppResult},
    models::{
        ChartAnnotation, ChartSeries, ChatStreamEvent, ChoroplethItem, EditorialInsight,
        EntityCard, FlowArc, FundingGapItem, KpiItem, SankeyLink, SankeyNode, ScatterPoint,
        SourceCitation, TableColumn, TreemapItem, VisualBlock,
    },
};

const MAX_TOOL_ROUNDS: usize = 5;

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

        for round in 0..=MAX_TOOL_ROUNDS {
            // After the last tool round, turn tools off so Gemini answers from the data it already has.
            let allow_tools = round < MAX_TOOL_ROUNDS;
            let turn = gemini
                .generate_with_tools(SYSTEM_PROMPT, &contents, &decls, allow_tools)
                .await?;

            contents.push(turn.model_content.clone());

            if turn.function_calls.is_empty() || !allow_tools {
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

            let _ = tx
                .send(ChatStreamEvent::Status {
                    message: "Synthesizing 360° intelligence briefing...".to_string(),
                })
                .await;
        }

        if final_text.trim().is_empty() {
            final_text = "I could not write an answer to this question. Any visuals above show the data I found. Please try a narrower question.".to_string();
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

    /// Generates the 4-Act Editorial Global 360° Intelligence Briefing from live UNHCR, UNRWA,
    /// World Bank, UN OCHA FTS, and UN News APIs. Every number is computed live from source data.
    pub async fn build_global_overview(&self) -> AppResult<Vec<VisualBlock>> {
        let latest = self.unhcr.fetch_latest_year().await;
        let start_year = (latest - 9).max(1951);

        let trend_q = UnhcrQuery {
            year_from: Some(start_year),
            year_to: Some(latest),
            limit: 1000,
            ..Default::default()
        };
        let unrwa_q = UnhcrQuery {
            year: Some(latest),
            limit: 50,
            ..Default::default()
        };
        let origins_q = UnhcrQuery {
            coo_all: true,
            year: Some(latest),
            limit: 5000,
            ..Default::default()
        };
        let corridors_call = FunctionCall {
            id: None,
            name: "get_movement_corridors".into(),
            args: json!({ "year": latest, "limit": 80 }),
        };
        let burden_call = FunctionCall {
            id: None,
            name: "get_host_burden_metrics".into(),
            args: json!({ "year": latest }),
        };
        let plans_call = FunctionCall {
            id: None,
            name: "get_funding_and_players".into(),
            args: json!({ "year": latest }),
        };
        let news_call = FunctionCall {
            id: None,
            name: "get_context_updates".into(),
            args: json!({ "query": "refugees", "limit": 5 }),
        };

        let (trend_res, unrwa_res, origins_res, corridors, burden, plans, news) = tokio::join!(
            self.unhcr.fetch_population(&trend_q),
            self.unhcr.fetch_unrwa(&unrwa_q),
            self.unhcr.fetch_population(&origins_q),
            self.execute_tool(corridors_call),
            self.execute_tool(burden_call),
            self.execute_tool(plans_call),
            self.execute_tool(news_call),
        );

        // 1. Compute verified 10-year global displacement trajectory
        let (trend_records, trend_url) = trend_res?;
        let mut by_year: BTreeMap<i64, (i64, i64, i64, i64, i64)> = BTreeMap::new();
        for r in trend_records {
            let e = by_year.entry(r.year).or_insert((0, 0, 0, 0, 0));
            e.0 += r.refugees;
            e.1 += r.asylum_seekers;
            e.2 += r.idps;
            e.3 += r.oip;
            e.4 += r.stateless;
        }
        let unrwa_total: Option<i64> = unrwa_res
            .ok()
            .map(|(recs, _)| recs.into_iter().map(|r| r.total).sum())
            .filter(|&total| total > 0);

        let (&first_y, &(f_ref, f_asy, f_idp, f_oip, _)) = by_year
            .iter()
            .next()
            .unwrap_or((&start_year, &(0, 0, 0, 0, 0)));
        let (&last_y, &(l_ref, l_asy, l_idp, l_oip, l_stateless)) = by_year
            .iter()
            .next_back()
            .unwrap_or((&latest, &(0, 0, 0, 0, 0)));

        let first_unhcr_tot = f_ref + f_asy + f_idp + f_oip;
        let last_unhcr_tot = l_ref + l_asy + l_idp + l_oip;
        let complete_total = last_unhcr_tot + unrwa_total.unwrap_or(0);
        let decade_growth_pct = if first_unhcr_tot > 0 {
            ((last_unhcr_tot - first_unhcr_tot) as f64 / first_unhcr_tot as f64) * 100.0
        } else {
            0.0
        };
        let idp_share_pct = if last_unhcr_tot > 0 {
            (l_idp as f64 / last_unhcr_tot as f64) * 100.0
        } else {
            0.0
        };

        // 2. Compute origin concentration (top 5 share of cross-border flight)
        let (origin_records, origin_url) = origins_res?;
        let mut orig_agg: HashMap<String, (String, i64, i64, i64)> = HashMap::new();
        let mut total_cross_border: i64 = 0;
        for r in origin_records {
            let xborder = r.refugees + r.asylum_seekers + r.oip;
            if xborder <= 0 {
                continue;
            }
            total_cross_border += xborder;
            let iso = r.coo_iso.unwrap_or_else(|| "UNK".into());
            if iso.len() != 3 || iso == "UNK" {
                continue;
            }
            let name = r.coo_name.unwrap_or_else(|| label_iso(&iso));
            let e = orig_agg.entry(iso).or_insert((name, 0, 0, 0));
            e.1 += r.refugees;
            e.2 += r.asylum_seekers;
            e.3 += r.oip;
        }
        let mut ranked_orig: Vec<(String, String, i64, i64, i64, i64)> = orig_agg
            .into_iter()
            .map(|(iso, (nm, refg, asy, oip))| (iso, nm, refg, asy, oip, refg + asy + oip))
            .collect();
        ranked_orig.sort_by(|a, b| b.5.cmp(&a.5));
        let top5_sum: i64 = ranked_orig.iter().take(5).map(|r| r.5).sum();
        let top5_share = if total_cross_border > 0 {
            (top5_sum as f64 / total_cross_border as f64) * 100.0
        } else {
            0.0
        };
        let top5_names: Vec<String> = ranked_orig
            .iter()
            .take(5)
            .map(|r| format!("{} ({})", clean_country_name(&r.1), format_compact(r.5)))
            .collect();

        // 3. Extract verified funding totals & worst-funded appeal from OCHA FTS block
        let funding = plans.visuals.iter().find_map(|v| match v {
            VisualBlock::FundingGapBars {
                global_coverage_pct,
                total_required_usd,
                total_funded_usd,
                total_gap_usd,
                items,
                ..
            } => {
                let worst = items
                    .iter()
                    .min_by(|a, b| a.coverage_pct.total_cmp(&b.coverage_pct))?;
                Some((
                    format_usd(*total_required_usd),
                    format_usd(*total_funded_usd),
                    format_usd(*total_gap_usd),
                    *global_coverage_pct,
                    format!("{} ({:.1}%)", worst.short_name, worst.coverage_pct),
                ))
            }
            _ => None,
        });

        // Extract top host-strain callout from World Bank × UNHCR ScatterMatrix
        let strain_headline = burden.visuals.iter().find_map(|v| match v {
            VisualBlock::ScatterMatrix { title, .. } => Some(title.clone()),
            _ => None,
        });

        // --- HERO BRIEFING (5-Second Insight) ---
        // A source that fails is left out of the text. It must never be shown as zero.
        let mut source_names = vec!["UNHCR"];
        let mut source_details = vec![format!("UNHCR ({})", format_compact(last_unhcr_tot))];
        let mut supporting_stats: Vec<KpiItem> = Vec::new();
        let mut insights: Vec<EditorialInsight> = Vec::new();

        let unrwa_label = unrwa_total.map(format_compact);
        let unrwa_group = match &unrwa_label {
            Some(total) => format!("{total} UNRWA Palestine refugees"),
            None => "UNRWA Palestine refugees".to_string(),
        };
        if let Some(total) = &unrwa_label {
            source_names.push("UNRWA");
            source_details.push(format!("UNRWA ({total})"));
        }
        if strain_headline.is_some() {
            source_names.push("World Bank");
            source_details.push("World Bank macro data".into());
        }

        let mut headline = format!(
            "{} people are forcibly displaced in {last_y}—up +{decade_growth_pct:.0}% since {first_y}.",
            format_compact(complete_total),
        );
        if let Some((required, funded, gap, coverage_pct, worst)) = &funding {
            let unmet_pct = (100.0 - coverage_pct).max(0.0);
            source_names.push("OCHA FTS");
            source_details.push(format!(
                "UN OCHA FTS ({funded} funded of {required} required across {last_y} appeals)"
            ));
            headline = format!(
                "{} people are forcibly displaced—yet {unmet_pct:.1}% of {last_y} humanitarian appeal funding ({gap}) is missing.",
                format_compact(complete_total),
            );
            supporting_stats.push(KpiItem {
                label: "Unmet Appeal Gap".into(),
                value: gap.clone(),
                delta: Some(format!("{coverage_pct:.1}% funded")),
                sublabel: Some(format!("{funded} of {required} required")),
                tone: Some("rose".into()),
            });
            insights.push(EditorialInsight {
                tag: "FUNDING CLIFF".into(),
                headline: format!(
                    "{unmet_pct:.1}% of {last_y} global appeal needs—{gap}—remain unfunded."
                ),
                evidence: format!(
                    "UN OCHA FTS tracks {funded} received against {required} required; the lowest-funded major appeal is {worst}."
                ),
                action: "Reallocate flexible pooled funding (CERF / country-based pooled funds) toward appeals below 40% coverage.".into(),
                confidence: "High · Official OCHA FTS".into(),
            });
        }

        supporting_stats.push(KpiItem {
            label: "Internally Displaced".into(),
            value: format!("{idp_share_pct:.1}%"),
            delta: Some(format_compact(l_idp)),
            sublabel: Some("Remain within own borders".into()),
            tone: Some("amber".into()),
        });
        supporting_stats.push(KpiItem {
            label: "Cross-Border Flight".into(),
            value: format_compact(total_cross_border + unrwa_total.unwrap_or(0)),
            delta: Some(format!("Top 5 UNHCR = {top5_share:.0}%")),
            sublabel: Some(format!(
                "{} UNHCR{} · {} stateless",
                format_compact(l_ref),
                unrwa_label
                    .as_ref()
                    .map(|total| format!(" · {total} UNRWA"))
                    .unwrap_or_default(),
                format_compact(l_stateless)
            )),
            tone: Some("sky".into()),
        });

        insights.push(EditorialInsight {
            tag: "IN-COUNTRY REALITY".into(),
            headline: format!(
                "{idp_share_pct:.1}% ({}) of UNHCR-tracked displaced people never cross a border.",
                format_compact(l_idp)
            ),
            evidence: format!(
                "IDPs outnumber UNHCR refugees ({}) by more than 2-to-1 and drove most of the +{decade_growth_pct:.0}% surge since {first_y}.",
                format_compact(l_ref)
            ),
            action: "Prioritize local NGO partnerships, cash-based assistance, and protection inside crisis states—not just border reception.".into(),
            confidence: "High · UNHCR Population API".into(),
        });
        if let Some(headline) = strain_headline {
            insights.push(EditorialInsight {
                tag: "CAPACITY PARADOX".into(),
                headline,
                evidence: "Cross-referencing UNHCR host stocks with World Bank GDP & population shows low-income neighbors absorb vastly higher burdens per resident and per $1B GDP.".into(),
                action: "Pair emergency relief with multi-year host-community infrastructure grants (schools, clinics, water) in frontline neighbors.".into(),
                confidence: "High · UNHCR × World Bank".into(),
            });
        }
        insights.push(EditorialInsight {
            tag: "CONCENTRATION".into(),
            headline: format!(
                "Just 5 origin crises drive {top5_share:.1}% ({}) of all cross-border flight.",
                format_compact(top5_sum)
            ),
            evidence: format!("Led by {}.", top5_names.join(", ")),
            action: "Build multi-year regional compact responses along the top 5 corridors rather than short-cycle emergency appeals.".into(),
            confidence: "High · UNHCR Corridor Matrix".into(),
        });

        let hero = VisualBlock::HeroBriefing {
            id: Uuid::new_v4().to_string(),
            kicker: format!("GLOBAL FORCED DISPLACEMENT BRIEFING · {last_y} LIVE DATA"),
            headline,
            subheadline: format!("Based on {}.", source_details.join(", ")),
            primary_stat: format_compact(complete_total),
            primary_label: if unrwa_total.is_some() {
                format!("Total Forcibly Displaced ({last_y} · UNHCR + UNRWA)")
            } else {
                format!("Total Forcibly Displaced ({last_y} · UNHCR only, UNRWA unavailable)")
            },
            supporting_stats,
            insights,
            citation: SourceCitation {
                source: source_names.join(" + "),
                dataset: "Integrated 360° Humanitarian Synthesis".into(),
                period: format!("{first_y}–{last_y}"),
                url: trend_url.clone(),
            },
        };

        // --- ACT I: ANNOTATED 10-YEAR SURGE ---
        let mut annotations = Vec::new();
        if by_year.contains_key(&2018) {
            annotations.push(ChartAnnotation {
                x: "2018".into(),
                label: "Venezuela exodus".into(),
            });
        }
        if by_year.contains_key(&2022) {
            annotations.push(ChartAnnotation {
                x: "2022".into(),
                label: "Ukraine war".into(),
            });
        }
        if by_year.contains_key(&2023) {
            annotations.push(ChartAnnotation {
                x: "2023".into(),
                label: "Sudan war".into(),
            });
        }

        let surge_chart = VisualBlock::Chart {
            id: Uuid::new_v4().to_string(),
            act_label: Some("ACT I · THE DECADE SURGE".into()),
            title: format!(
                "Forced displacement grew +{decade_growth_pct:.0}% since {first_y}—driven primarily by people displaced inside their own borders"
            ),
            subtitle: Some(format!(
                "UNHCR end-year populations ({first_y}–{last_y}, excluding {unrwa_group}). Direct labels at {last_y}."
            )),
            chart_type: "line".into(),
            categories: by_year.keys().map(|y| y.to_string()).collect(),
            series: vec![
                ChartSeries {
                    name: "Internally Displaced (IDPs)".into(),
                    data: by_year.values().map(|v| v.2 as f64).collect(),
                    stack: None,
                    color: Some("#dc2626".into()), // Single signal accent on the dominant driver
                },
                ChartSeries {
                    name: "Refugees (UNHCR)".into(),
                    data: by_year.values().map(|v| v.0 as f64).collect(),
                    stack: None,
                    color: Some("#0284c7".into()),
                },
                ChartSeries {
                    name: "Asylum-Seekers".into(),
                    data: by_year.values().map(|v| v.1 as f64).collect(),
                    stack: None,
                    color: Some("#64748b".into()),
                },
                ChartSeries {
                    name: "Other in Need (OIP)".into(),
                    data: by_year.values().map(|v| v.3 as f64).collect(),
                    stack: None,
                    color: Some("#94a3b8".into()),
                },
            ],
            unit: "people".into(),
            annotations,
            direct_labels: true,
            citation: SourceCitation {
                source: "UNHCR".into(),
                dataset: "Population Statistics API v1".into(),
                period: format!("{first_y}–{last_y}"),
                url: trend_url,
            },
        };

        // --- ACT II: GEOGRAPHY & ORIGIN CONCENTRATION ---
        let mut visuals = vec![hero, surge_chart];

        for v in corridors.visuals {
            if let VisualBlock::FlowMap {
                id,
                flows,
                citation,
                ..
            } = v
            {
                visuals.push(VisualBlock::FlowMap {
                    id,
                    act_label: Some("ACT II · MOVEMENT & CONCENTRATION".into()),
                    title: format!(
                        "Just 5 origin crises drive {top5_share:.1}% of all {} cross-border refugee movement",
                        format_compact(total_cross_border)
                    ),
                    subtitle: Some(
                        "Ring area & ribbon width scale directly with people. Click any country ring to isolate its corridors, or scrub the timeline below."
                            .into(),
                    ),
                    flows,
                    citation,
                });
            }
        }

        let top10_orig: Vec<_> = ranked_orig.into_iter().take(10).collect();
        visuals.push(VisualBlock::Chart {
            id: Uuid::new_v4().to_string(),
            act_label: Some("ACT II · ORIGIN BREAKDOWN".into()),
            title: format!(
                "{} leads cross-border displacement at {}, followed by {} and {}",
                clean_country_name(&top10_orig.first().map(|r| r.1.as_str()).unwrap_or("Venezuela")),
                format_compact(top10_orig.first().map(|r| r.5).unwrap_or(0)),
                clean_country_name(&top10_orig.get(1).map(|r| r.1.as_str()).unwrap_or("Ukraine")),
                clean_country_name(&top10_orig.get(2).map(|r| r.1.as_str()).unwrap_or("Syria")),
            ),
            subtitle: Some(format!(
                "Top 10 countries of origin in {last_y} (Refugees + Asylum-Seekers + OIP; excludes {unrwa_group})"
            )),
            chart_type: "horizontal_bar".into(),
            categories: top10_orig
                .iter()
                .map(|r| clean_country_name(&r.1))
                .collect(),
            series: vec![
                ChartSeries {
                    name: "Refugees".into(),
                    data: top10_orig.iter().map(|r| r.2 as f64).collect(),
                    stack: Some("orig".into()),
                    color: Some("#dc2626".into()),
                },
                ChartSeries {
                    name: "Other in Need (OIP)".into(),
                    data: top10_orig.iter().map(|r| r.4 as f64).collect(),
                    stack: Some("orig".into()),
                    color: Some("#64748b".into()),
                },
                ChartSeries {
                    name: "Asylum-Seekers".into(),
                    data: top10_orig.iter().map(|r| r.3 as f64).collect(),
                    stack: Some("orig".into()),
                    color: Some("#94a3b8".into()),
                },
            ],
            unit: "people".into(),
            annotations: vec![],
            direct_labels: true,
            citation: SourceCitation {
                source: "UNHCR".into(),
                dataset: "Population Statistics API v1".into(),
                period: last_y.to_string(),
                url: origin_url,
            },
        });

        // --- ACT III: HOST CAPACITY PARADOX (UNHCR × WORLD BANK) ---
        for v in burden.visuals {
            if matches!(v, VisualBlock::ScatterMatrix { .. }) {
                visuals.push(v);
            }
        }

        // --- ACT IV: FUNDING REALITY & ACTION (UN OCHA FTS) ---
        for v in plans.visuals {
            if matches!(v, VisualBlock::FundingGapBars { .. }) {
                visuals.push(v);
            }
        }

        for v in news.visuals {
            if let VisualBlock::ContextFeed {
                id,
                items,
                citation,
                ..
            } = v
            {
                visuals.push(VisualBlock::ContextFeed {
                    id,
                    act_label: Some("ACT IV · LIVE FIELD DISPATCHES".into()),
                    title: "Latest UN Humanitarian & Refugee Field Reports".into(),
                    items,
                    citation,
                });
            }
        }

        Ok(visuals)
    }

    async fn execute_tool(&self, fc: FunctionCall) -> ToolOutcome {
        let call_id = fc.id.clone();
        let name = fc.name.clone();
        let res = match name.as_str() {
            "resolve_locations" => self.tool_resolve_locations(&fc.args).await,
            "get_population_stats" => self.tool_population_stats(&fc.args).await,
            "compare_countries" => self.tool_compare_countries(&fc.args).await,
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
        let viz_type = args
            .get("viz_type")
            .and_then(Value::as_str)
            .unwrap_or("auto");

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

                let full_count = ranked.len();
                let top_cap = if viz_type == "choropleth" {
                    full_count.min(180)
                } else if viz_type == "treemap" {
                    limit.clamp(8, 25)
                } else {
                    limit.clamp(3, 25)
                };
                ranked.truncate(top_cap);

                if ranked.is_empty() {
                    return Ok(ToolOutcome {
                        id: None,
                        name: "get_population_stats".into(),
                        response_json: json!({
                            "no_data": true,
                            "message": format!("No UNHCR population ranking data is available for {year_to} with the requested filters.")
                        }),
                        visuals: vec![],
                        citations: vec![],
                    });
                }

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

                let leader_title = if let Some(top1) = ranked.first() {
                    format!(
                        "{} leads {scope_label} at {} ({year_to})",
                        clean_country_name(&top1.1),
                        format_compact(top1.6)
                    )
                } else {
                    format!("{scope_label} ({year_to})")
                };

                let rows: Vec<Map<String, Value>> = ranked
                    .iter()
                    .take(25)
                    .enumerate()
                    .map(|(idx, r)| {
                        let mut m = Map::new();
                        m.insert("rank".into(), json!(idx + 1));
                        m.insert("country".into(), json!(clean_country_name(&r.1)));
                        m.insert("iso3".into(), json!(r.0));
                        m.insert("refugees".into(), json!(r.2));
                        m.insert("asylum_seekers".into(), json!(r.3));
                        m.insert("oip".into(), json!(r.4));
                        m.insert("total".into(), json!(r.6));
                        m
                    })
                    .collect();

                let primary_visual = match viz_type {
                    "table" => VisualBlock::Table {
                        id: Uuid::new_v4().to_string(),
                        title: format!("{scope_label} ({year_to})"),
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
                    },
                    "choropleth" => VisualBlock::ChoroplethMap {
                        id: Uuid::new_v4().to_string(),
                        act_label: None,
                        title: leader_title,
                        subtitle: Some(format!(
                            "World choropleth across {} countries ({year_to}) — Refugees + Asylum-Seekers + OIP",
                            ranked.len()
                        )),
                        metric_label: if by_origin {
                            "Displaced from Origin".into()
                        } else {
                            "Displaced Hosted".into()
                        },
                        unit: "people".into(),
                        items: ranked
                            .iter()
                            .map(|r| ChoroplethItem {
                                iso3: r.0.clone(),
                                name: clean_country_name(&r.1),
                                map_name: iso3_to_world_atlas_name(&r.0, &r.1),
                                value: r.6 as f64,
                            })
                            .collect(),
                        citation: citation.clone(),
                    },
                    "treemap" => VisualBlock::Treemap {
                        id: Uuid::new_v4().to_string(),
                        act_label: None,
                        title: leader_title,
                        subtitle: Some("Proportional area share — Refugees + Asylum-Seekers + OIP".into()),
                        items: ranked
                            .iter()
                            .map(|r| TreemapItem {
                                name: clean_country_name(&r.1),
                                value: r.6 as f64,
                                iso3: Some(r.0.clone()),
                                category: None,
                            })
                            .collect(),
                        unit: "people".into(),
                        citation: citation.clone(),
                    },
                    _ => {
                        let categories: Vec<String> = ranked
                            .iter()
                            .map(|r| clean_country_name(&r.1))
                            .collect();
                        VisualBlock::Chart {
                            id: Uuid::new_v4().to_string(),
                            act_label: None,
                            title: leader_title,
                            subtitle: Some("Stacked breakdown: Refugees, Asylum-Seekers, and Other People in Need of International Protection".into()),
                            chart_type: "horizontal_bar".into(),
                            categories,
                            series: vec![
                                ChartSeries {
                                    name: "Refugees".into(),
                                    data: ranked.iter().map(|r| r.2 as f64).collect(),
                                    stack: Some("total".into()),
                                    color: Some("#dc2626".into()),
                                },
                                ChartSeries {
                                    name: "Asylum-Seekers".into(),
                                    data: ranked.iter().map(|r| r.3 as f64).collect(),
                                    stack: Some("total".into()),
                                    color: Some("#64748b".into()),
                                },
                                ChartSeries {
                                    name: "Other in Need (OIP)".into(),
                                    data: ranked.iter().map(|r| r.4 as f64).collect(),
                                    stack: Some("total".into()),
                                    color: Some("#94a3b8".into()),
                                },
                            ],
                            unit: "people".into(),
                            annotations: vec![],
                            direct_labels: true,
                            citation: citation.clone(),
                        }
                    }
                };

                Ok(ToolOutcome {
                    id: None,
                    name: "get_population_stats".into(),
                    response_json: json!({
                        "mode": mode,
                        "year": year_to,
                        "viz_type": viz_type,
                        "rankings": rows
                    }),
                    visuals: vec![primary_visual],
                    citations: vec![citation],
                })
            }
            _ => {
                // Multi-year trend — returns ONLY the single requested visual (chart, table, or kpi)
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
                    (Some(o), Some(a)) => format!("{} → {}", clean_country_name(&label_iso(o)), clean_country_name(&label_iso(a))),
                    (Some(o), None) => format!("Displaced from {}", clean_country_name(&label_iso(o))),
                    (None, Some(a)) => format!("Hosted in {}", clean_country_name(&label_iso(a))),
                    (None, None) => "Global Forced Displacement".to_string(),
                };

                let total_any: i64 = by_year
                    .values()
                    .map(|v| v.0 + v.1 + v.2 + v.3 + v.4)
                    .sum();
                if by_year.is_empty() || total_any == 0 {
                    return Ok(ToolOutcome {
                        id: None,
                        name: "get_population_stats".into(),
                        response_json: json!({
                            "no_data": true,
                            "message": format!("No UNHCR population data is available for {scope_title} ({year_from}–{year_to}).")
                        }),
                        visuals: vec![],
                        citations: vec![],
                    });
                }

                let citation = SourceCitation {
                    source: "UNHCR".into(),
                    dataset: "Refugee Population Statistics API v1".into(),
                    period: format!("{year_from}–{year_to}"),
                    url,
                };

                let years: Vec<String> = by_year.keys().map(|y| y.to_string()).collect();
                let latest_entry = by_year.iter().next_back();
                let prev_entry = by_year.iter().rev().nth(1);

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

                let single_visual = match viz_type {
                    "table" => VisualBlock::Table {
                        id: Uuid::new_v4().to_string(),
                        title: format!("{scope_title} — Annual Breakdown ({year_from}–{year_to})"),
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
                    },
                    "kpi" => {
                        let (&ly, &(refg, asy, idp, oip, stateless)) =
                            latest_entry.unwrap_or((&year_to, &(0, 0, 0, 0, 0)));
                        let total = refg + asy + idp + oip;
                        let delta = prev_entry.map(|(_, &(pr, pa, pi, po, _))| {
                            format_pct_delta(total, pr + pa + pi + po)
                        });
                        VisualBlock::KpiStrip {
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
                                    sublabel: Some(format!(
                                        "Incl. {} OIP · {} stateless",
                                        format_compact(oip),
                                        format_compact(stateless)
                                    )),
                                    tone: Some("emerald".into()),
                                },
                            ],
                            citation: citation.clone(),
                        }
                    }
                    _ => {
                        let use_line = viz_type == "line";
                        let has_idp = by_year.values().any(|v| v.2 > 0);
                        let stack_opt = if use_line { None } else { Some("disp".into()) };
                        let mut series = vec![
                            ChartSeries {
                                name: "Refugees".into(),
                                data: by_year.values().map(|v| v.0 as f64).collect(),
                                stack: stack_opt.clone(),
                                color: Some("#dc2626".into()),
                            },
                            ChartSeries {
                                name: "Asylum-Seekers".into(),
                                data: by_year.values().map(|v| v.1 as f64).collect(),
                                stack: stack_opt.clone(),
                                color: Some("#64748b".into()),
                            },
                        ];
                        if has_idp {
                            series.push(ChartSeries {
                                name: "IDPs".into(),
                                data: by_year.values().map(|v| v.2 as f64).collect(),
                                stack: stack_opt.clone(),
                                color: Some("#0284c7".into()),
                            });
                        }
                        if by_year.values().any(|v| v.3 > 0) {
                            series.push(ChartSeries {
                                name: "Other in Need (OIP)".into(),
                                data: by_year.values().map(|v| v.3 as f64).collect(),
                                stack: stack_opt,
                                color: Some("#94a3b8".into()),
                            });
                        }

                        VisualBlock::Chart {
                            id: Uuid::new_v4().to_string(),
                            act_label: None,
                            title: format!("{scope_title} Trend ({year_from}–{year_to})"),
                            subtitle: Some(if use_line {
                                "Annual end-of-year population lines (switch to Area or Data / CSV above)".into()
                            } else {
                                "Annual end-of-year population figures (switch to Lines or Data / CSV above)".into()
                            }),
                            chart_type: if use_line { "line".into() } else { "area".into() },
                            categories: years,
                            series,
                            unit: "people".into(),
                            annotations: vec![],
                            direct_labels: use_line,
                            citation: citation.clone(),
                        }
                    }
                };

                Ok(ToolOutcome {
                    id: None,
                    name: "get_population_stats".into(),
                    response_json: json!({
                        "scope": scope_title,
                        "viz_type": viz_type,
                        "years": table_rows
                    }),
                    visuals: vec![single_visual],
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

        let (mut ranked, url) = self
            .unhcr
            .fetch_corridors(coo.clone(), coa.clone(), year)
            .await?;
        ranked.truncate(limit.clamp(5, 120));

        let viz_type = args
            .get("viz_type")
            .and_then(Value::as_str)
            .unwrap_or("flow_map");

        let scope = match (&coo, &coa) {
            (Some(o), _) => format!("Outbound Refugee Corridors from {}", clean_country_name(&label_iso(o))),
            (_, Some(a)) => format!("Inbound Refugee Corridors into {}", clean_country_name(&label_iso(a))),
            _ => "Global Refugee Movement Map".to_string(),
        };

        if ranked.is_empty() {
            return Ok(ToolOutcome {
                id: None,
                name: "get_movement_corridors".into(),
                response_json: json!({
                    "no_data": true,
                    "message": format!("No UNHCR movement corridor data is available for {scope} in {year}.")
                }),
                visuals: vec![],
                citations: vec![],
            });
        }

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

        for (idx, c) in ranked.iter().enumerate() {
            arcs.extend(c.to_arc());

            if idx < 16 {
                let src_label = format!("Origin: {}", clean_country_name(&c.from_name));
                let dst_label = format!("Host: {}", clean_country_name(&c.to_name));
                sankey_nodes_set.insert(src_label.clone());
                sankey_nodes_set.insert(dst_label.clone());
                sankey_links.push(SankeyLink {
                    source: src_label,
                    target: dst_label,
                    value: c.people as f64,
                });
            }

            if idx < 25 {
                let mut m = Map::new();
                m.insert("origin".into(), json!(clean_country_name(&c.from_name)));
                m.insert("origin_iso3".into(), json!(c.from_iso3));
                m.insert("host".into(), json!(clean_country_name(&c.to_name)));
                m.insert("host_iso3".into(), json!(c.to_iso3));
                m.insert("displaced".into(), json!(c.people));
                table_rows.push(m);
            }
        }

        let sankey_nodes: Vec<SankeyNode> = sankey_nodes_set
            .into_iter()
            .map(|name| SankeyNode { name })
            .collect();

        // Emit ONLY the single requested visual (flow_map, sankey, or table)
        let mut visuals = Vec::new();
        match viz_type {
            "sankey" if !sankey_links.is_empty() => {
                visuals.push(VisualBlock::Sankey {
                    id: Uuid::new_v4().to_string(),
                    title: format!("{scope} ({year})"),
                    subtitle: Some("Origin → Host displacement volume".into()),
                    nodes: sankey_nodes,
                    links: sankey_links,
                    unit: "people".into(),
                    citation: citation.clone(),
                });
            }
            "table" => {
                visuals.push(VisualBlock::Table {
                    id: Uuid::new_v4().to_string(),
                    title: format!("{scope} ({year})"),
                    subtitle: None,
                    columns: vec![
                        TableColumn { key: "origin".into(), label: "Origin Country".into(), align: "left".into(), format: "text".into() },
                        TableColumn { key: "host".into(), label: "Host Country".into(), align: "left".into(), format: "text".into() },
                        TableColumn { key: "displaced".into(), label: "Displaced Population".into(), align: "right".into(), format: "number".into() },
                    ],
                    rows: table_rows.clone(),
                    citation: citation.clone(),
                });
            }
            _ if !arcs.is_empty() => {
                visuals.push(VisualBlock::FlowMap {
                    id: Uuid::new_v4().to_string(),
                    act_label: None,
                    title: format!("{scope} ({year})"),
                    subtitle: Some("Click any country ring to illuminate its origin → asylum paths · Toggle Origin (Red) / Asylum (Blue)".into()),
                    flows: arcs,
                    citation: citation.clone(),
                });
            }
            _ => {}
        }

        Ok(ToolOutcome {
            id: None,
            name: "get_movement_corridors".into(),
            response_json: json!({
                "year": year,
                "viz_type": viz_type,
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
        let explicit_year = args.get("year").and_then(Value::as_i64);
        let requested_year = explicit_year.unwrap_or(latest);
        let viz_type = args
            .get("viz_type")
            .and_then(Value::as_str)
            .unwrap_or("pyramid");

        let scope = match (&coo, &coa) {
            (Some(o), Some(a)) => format!("refugees from {} living in {}", clean_country_name(&label_iso(o)), clean_country_name(&label_iso(a))),
            (Some(o), None) => format!("refugees from {}", clean_country_name(&label_iso(o))),
            (None, Some(a)) => format!("refugees living in {}", clean_country_name(&label_iso(a))),
            (None, None) => "refugees worldwide".to_string(),
        };

        // Helper closure-style query for a candidate year
        let mut effective_year = requested_year;
        let mut records = Vec::new();
        let mut url = String::new();
        let mut found_year: Option<i64> = None;

        // If user explicitly requested a specific year, check that year first!
        if let Some(exact_y) = explicit_year {
            let q = UnhcrQuery {
                coo: coo.clone(),
                coa: coa.clone(),
                year: Some(exact_y),
                limit: 2000,
                ..Default::default()
            };
            let (recs, u) = self.unhcr.fetch_demographics(&q).await?;
            let sum: i64 = recs
                .iter()
                .map(|r| {
                    r.f_0_4 + r.f_5_11 + r.f_12_17 + r.f_18_59 + r.f_60
                        + r.m_0_4 + r.m_5_11 + r.m_12_17 + r.m_18_59 + r.m_60
                })
                .sum();
            if sum > 0 {
                records = recs;
                url = u;
                found_year = Some(exact_y);
            } else {
                // Probe earlier years ONLY to inform the user what latest year IS available — do NOT silently plot a different year!
                let mut latest_avail: Option<i64> = None;
                for offset in 1..=3i64 {
                    let cy = (exact_y - offset).max(2001);
                    let pq = UnhcrQuery {
                        coo: coo.clone(),
                        coa: coa.clone(),
                        year: Some(cy),
                        limit: 2000,
                        ..Default::default()
                    };
                    if let Ok((precs, _)) = self.unhcr.fetch_demographics(&pq).await {
                        let psum: i64 = precs
                            .iter()
                            .map(|r| {
                                r.f_0_4 + r.f_5_11 + r.f_12_17 + r.f_18_59 + r.f_60
                                    + r.m_0_4 + r.m_5_11 + r.m_12_17 + r.m_18_59 + r.m_60
                            })
                            .sum();
                        if psum > 0 {
                            latest_avail = Some(cy);
                            break;
                        }
                    }
                }
                return Ok(ToolOutcome {
                    id: None,
                    name: "get_demographics".into(),
                    response_json: json!({
                        "no_data": true,
                        "scope": scope,
                        "requested_year": exact_y,
                        "latest_available_year": latest_avail,
                        "message": match latest_avail {
                            Some(y) => format!("No UNHCR age/sex demographic data is available for {scope} in {exact_y}. The latest published year with data is {y}."),
                            None => format!("No UNHCR age/sex demographic data is available for {scope} in {exact_y}."),
                        }
                    }),
                    visuals: vec![],
                    citations: vec![],
                });
            }
        } else {
            // No specific year requested — find the latest published year automatically
            for offset in 0..=3i64 {
                let candidate_year = (requested_year - offset).max(2001);
                let q = UnhcrQuery {
                    coo: coo.clone(),
                    coa: coa.clone(),
                    year: Some(candidate_year),
                    limit: 2000,
                    ..Default::default()
                };
                let (recs, u) = self.unhcr.fetch_demographics(&q).await?;
                let cohort_sum: i64 = recs
                    .iter()
                    .map(|r| {
                        r.f_0_4 + r.f_5_11 + r.f_12_17 + r.f_18_59 + r.f_60
                            + r.m_0_4 + r.m_5_11 + r.m_12_17 + r.m_18_59 + r.m_60
                    })
                    .sum();
                if cohort_sum > 0 {
                    effective_year = candidate_year;
                    records = recs;
                    url = u;
                    found_year = Some(candidate_year);
                    break;
                }
            }
        }

        if found_year.is_none() {
            return Ok(ToolOutcome {
                id: None,
                name: "get_demographics".into(),
                response_json: json!({
                    "no_data": true,
                    "scope": scope,
                    "message": format!("No UNHCR age/sex demographic data is available for {scope}.")
                }),
                visuals: vec![],
                citations: vec![],
            });
        }

        let (mut f0, mut f5, mut f12, mut f18, mut f60) = (0i64, 0, 0, 0, 0);
        let (mut m0, mut m5, mut m12, mut m18, mut m60) = (0i64, 0, 0, 0, 0);
        let mut all_refugees = 0i64;

        for r in records {
            f0 += r.f_0_4;
            f5 += r.f_5_11;
            f12 += r.f_12_17;
            f18 += r.f_18_59;
            f60 += r.f_60;
            m0 += r.m_0_4;
            m5 += r.m_5_11;
            m12 += r.m_12_17;
            m18 += r.m_18_59;
            m60 += r.m_60;
            all_refugees += r.total;
        }

        // Shares are of people whose age and sex are known. UNHCR does not have both for everyone.
        let f_tot = f0 + f5 + f12 + f18 + f60;
        let m_tot = m0 + m5 + m12 + m18 + m60;
        let total = f_tot + m_tot;
        let children = f0 + f5 + f12 + m0 + m5 + m12;
        let pct_female = (f_tot as f64 / total as f64) * 100.0;
        let pct_children = (children as f64 / total as f64) * 100.0;

        let year = effective_year;
        let citation = SourceCitation {
            source: "UNHCR".into(),
            dataset: "Demographics API v1".into(),
            period: year.to_string(),
            url,
        };

        let pyramid = VisualBlock::PopulationPyramid {
            id: Uuid::new_v4().to_string(),
            act_label: Some("DEMOGRAPHICS · AGE & GENDER PYRAMID".into()),
            title: format!(
                "Children make up {pct_children:.1}% of {scope} ({pct_female:.1}% female · {year})"
            ),
            subtitle: Some(format!(
                "Based on the {} of {} refugees whose age and sex are known ({year}) — switch views for Pyramid, Grouped Bar, Donut, or CSV",
                format_compact(total),
                format_compact(all_refugees)
            )),
            cohorts: vec![
                "0–4".into(),
                "5–11".into(),
                "12–17".into(),
                "18–59".into(),
                "60+".into(),
            ],
            female: vec![f0, f5, f12, f18, f60],
            male: vec![m0, m5, m12, m18, m60],
            female_total: f_tot,
            male_total: m_tot,
            children_total: children,
            total,
            preferred_view: viz_type.to_string(),
            citation: citation.clone(),
        };

        Ok(ToolOutcome {
            id: None,
            name: "get_demographics".into(),
            response_json: json!({
                "year": year,
                "scope": scope,
                "viz_type": viz_type,
                "refugees_total": all_refugees,
                "refugees_with_known_age_and_sex": total,
                "female_total": f_tot,
                "male_total": m_tot,
                "children_under_18": children,
                "pct_children": pct_children,
                "pct_female": pct_female,
                "cohorts": {
                    "0-4": { "female": f0, "male": m0 },
                    "5-11": { "female": f5, "male": m5 },
                    "12-17": { "female": f12, "male": m12 },
                    "18-59": { "female": f18, "male": m18 },
                    "60+": { "female": f60, "male": m60 }
                }
            }),
            visuals: vec![pyramid],
            citations: vec![citation],
        })
    }

    /// Compares 2–6 countries side-by-side on one unified multi-year directly-labeled line chart.
    async fn tool_compare_countries(&self, args: &Value) -> AppResult<ToolOutcome> {
        let latest = self.unhcr.fetch_latest_year().await;
        let countries: Vec<String> = args
            .get("countries_iso3")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_uppercase())
                    .filter(|s| s.len() == 3)
                    .take(6)
                    .collect()
            })
            .unwrap_or_default();

        if countries.len() < 2 {
            return Err(AppError::BadRequest(
                "compare_countries requires at least 2 ISO3 country codes".into(),
            ));
        }

        let role = args.get("role").and_then(Value::as_str).unwrap_or("origin");
        let metric = args
            .get("metric")
            .and_then(Value::as_str)
            .unwrap_or("cross_border");
        let year_to = args.get("year_to").and_then(Value::as_i64).unwrap_or(latest);
        let year_from = args
            .get("year_from")
            .and_then(Value::as_i64)
            .unwrap_or((year_to - 9).max(1951));

        let futs = countries.iter().map(|iso| {
            let q = UnhcrQuery {
                coo: if role == "origin" { Some(iso.clone()) } else { None },
                coa: if role == "host" { Some(iso.clone()) } else { None },
                year_from: Some(year_from),
                year_to: Some(year_to),
                limit: 2000,
                ..Default::default()
            };
            let iso_clone = iso.clone();
            async move { (iso_clone, self.unhcr.fetch_population(&q).await) }
        });

        let results = join_all(futs).await;
        let mut all_years: std::collections::BTreeSet<i64> = std::collections::BTreeSet::new();
        let mut per_country: Vec<(String, String, BTreeMap<i64, i64>)> = Vec::new();
        let mut sample_url = String::from("https://api.unhcr.org/population/v1/population/");

        for (iso, res) in results {
            let (records, url) = res?;
            sample_url = url;
            let mut by_y: BTreeMap<i64, i64> = BTreeMap::new();
            for r in records {
                let val = match metric {
                    "refugees" => r.refugees,
                    "asylum_seekers" => r.asylum_seekers,
                    "idps" => r.idps,
                    "total" => r.refugees + r.asylum_seekers + r.oip + r.idps,
                    _ => r.refugees + r.asylum_seekers + r.oip,
                };
                *by_y.entry(r.year).or_insert(0) += val;
                all_years.insert(r.year);
            }
            let cname = clean_country_name(&label_iso(&iso));
            per_country.push((iso, cname, by_y));
        }

        per_country.sort_by(|a, b| {
            let av = a.2.values().next_back().copied().unwrap_or(0);
            let bv = b.2.values().next_back().copied().unwrap_or(0);
            bv.cmp(&av)
        });

        let colors = ["#dc2626", "#0284c7", "#d97706", "#0d9488", "#7c3aed", "#64748b"];
        let years_vec: Vec<i64> = all_years.into_iter().collect();
        let categories: Vec<String> = years_vec.iter().map(|y| y.to_string()).collect();

        let series: Vec<ChartSeries> = per_country
            .iter()
            .enumerate()
            .map(|(i, (_, cname, by_y))| ChartSeries {
                name: cname.clone(),
                data: years_vec
                    .iter()
                    .map(|y| by_y.get(y).copied().unwrap_or(0) as f64)
                    .collect(),
                stack: None,
                color: Some(colors[i % colors.len()].to_string()),
            })
            .collect();

        let metric_label = match metric {
            "refugees" => "UNHCR Refugees",
            "asylum_seekers" => "Asylum-Seekers",
            "idps" => "Internally Displaced (IDPs)",
            "total" => "Total Forcibly Displaced",
            _ => "Cross-Border Displaced (Refugees + Asylum + OIP)",
        };

        let leader_headline = if let Some((_, top_name, by_y)) = per_country.first() {
            let latest_val = by_y.values().next_back().copied().unwrap_or(0);
            let role_txt = if role == "host" { "hosting" } else { "origin displacement" };
            format!(
                "{top_name} leads {role_txt} at {} ({year_to}) across compared countries",
                format_compact(latest_val)
            )
        } else {
            format!("Multi-Country Comparison ({year_from}–{year_to})")
        };

        let citation = SourceCitation {
            source: "UNHCR".into(),
            dataset: format!("Multi-Country Comparison · {metric_label}"),
            period: format!("{year_from}–{year_to}"),
            url: sample_url,
        };

        let chart = VisualBlock::Chart {
            id: Uuid::new_v4().to_string(),
            act_label: Some("MULTI-COUNTRY COMPARISON".into()),
            title: leader_headline,
            subtitle: Some(format!("{metric_label} ({year_from}–{year_to}) · Direct end-of-line labels")),
            chart_type: "line".into(),
            categories,
            series,
            unit: "people".into(),
            annotations: vec![],
            direct_labels: true,
            citation: citation.clone(),
        };

        let summary_rows: Vec<Value> = per_country
            .iter()
            .map(|(iso, cname, by_y)| {
                let first_v = by_y.values().next().copied().unwrap_or(0);
                let last_v = by_y.values().next_back().copied().unwrap_or(0);
                json!({
                    "iso3": iso,
                    "country": cname,
                    "start_value": first_v,
                    "latest_value": last_v,
                    "by_year": by_y
                })
            })
            .collect();

        Ok(ToolOutcome {
            id: None,
            name: "compare_countries".into(),
            response_json: json!({
                "role": role,
                "metric": metric,
                "period": format!("{year_from}-{year_to}"),
                "comparison": summary_rows
            }),
            visuals: vec![chart],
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
                if by_year.values().all(|v| v.0 + v.1 + v.2 + v.3 == 0) {
                    return Ok(no_data("get_asylum_and_solutions", format!("No UNHCR asylum decision data is available for {scope} ({year_from}–{year_to}).")));
                }
                let citation = SourceCitation {
                    source: "UNHCR".into(),
                    dataset: "Asylum Decisions API v1".into(),
                    period: format!("{year_from}–{year_to}"),
                    url,
                };
                let chart = VisualBlock::Chart {
                    id: Uuid::new_v4().to_string(),
                    act_label: None,
                    title: format!("Asylum Decisions — {scope} ({year_from}–{year_to})"),
                    subtitle: Some("Substantive recognition vs. rejection & administrative closures".into()),
                    chart_type: "stacked_bar".into(),
                    categories: by_year.keys().map(|y| y.to_string()).collect(),
                    series: vec![
                        ChartSeries {
                            name: "Recognized".into(),
                            data: by_year.values().map(|v| v.0 as f64).collect(),
                            stack: Some("dec".into()),
                            color: Some("#0284c7".into()),
                        },
                        ChartSeries {
                            name: "Complementary Protection".into(),
                            data: by_year.values().map(|v| v.1 as f64).collect(),
                            stack: Some("dec".into()),
                            color: Some("#38bdf8".into()),
                        },
                        ChartSeries {
                            name: "Rejected".into(),
                            data: by_year.values().map(|v| v.2 as f64).collect(),
                            stack: Some("dec".into()),
                            color: Some("#dc2626".into()),
                        },
                        ChartSeries {
                            name: "Otherwise Closed".into(),
                            data: by_year.values().map(|v| v.3 as f64).collect(),
                            stack: Some("dec".into()),
                            color: Some("#94a3b8".into()),
                        },
                    ],
                    unit: "claims".into(),
                    annotations: vec![],
                    direct_labels: false,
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
                if by_year.values().all(|v| v.0 + v.1 + v.2 == 0) {
                    return Ok(no_data("get_asylum_and_solutions", format!("No UNHCR returns, resettlement or naturalization data is available for {scope} ({year_from}–{year_to}).")));
                }
                let citation = SourceCitation {
                    source: "UNHCR".into(),
                    dataset: "Durable Solutions API v1".into(),
                    period: format!("{year_from}–{year_to}"),
                    url,
                };
                let chart = VisualBlock::Chart {
                    id: Uuid::new_v4().to_string(),
                    act_label: None,
                    title: format!("Durable Solutions — {scope} ({year_from}–{year_to})"),
                    subtitle: Some("Voluntary returns, third-country resettlement, and naturalization".into()),
                    chart_type: "bar".into(),
                    categories: by_year.keys().map(|y| y.to_string()).collect(),
                    series: vec![
                        ChartSeries {
                            name: "Voluntary Returns".into(),
                            data: by_year.values().map(|v| v.0 as f64).collect(),
                            stack: None,
                            color: Some("#0284c7".into()),
                        },
                        ChartSeries {
                            name: "Resettlement".into(),
                            data: by_year.values().map(|v| v.1 as f64).collect(),
                            stack: None,
                            color: Some("#dc2626".into()),
                        },
                        ChartSeries {
                            name: "Naturalization".into(),
                            data: by_year.values().map(|v| v.2 as f64).collect(),
                            stack: None,
                            color: Some("#64748b".into()),
                        },
                    ],
                    unit: "people".into(),
                    annotations: vec![],
                    direct_labels: false,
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
                if by_year.values().all(|&v| v == 0) {
                    return Ok(no_data("get_asylum_and_solutions", format!("No UNHCR data on new asylum applications is available for {scope} ({year_from}–{year_to}).")));
                }
                let citation = SourceCitation {
                    source: "UNHCR".into(),
                    dataset: "Asylum Applications API v1".into(),
                    period: format!("{year_from}–{year_to}"),
                    url,
                };
                let chart = VisualBlock::Chart {
                    id: Uuid::new_v4().to_string(),
                    act_label: None,
                    title: format!("New Asylum Applications — {scope} ({year_from}–{year_to})"),
                    subtitle: Some("New claims per year, without appeals or repeat claims".into()),
                    chart_type: "line".into(),
                    categories: by_year.keys().map(|y| y.to_string()).collect(),
                    series: vec![ChartSeries {
                        name: "Applications".into(),
                        data: by_year.values().map(|&v| v as f64).collect(),
                        stack: None,
                        color: Some("#dc2626".into()),
                    }],
                    unit: "claims".into(),
                    annotations: vec![],
                    direct_labels: true,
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
        let year = args
            .get("year")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| i64::from(Utc::now().year()));
        let iso = clean_iso(args.get("country_iso3"));

        if let Some(country_iso) = iso {
            let summary = self.fts.fetch_country_funding(&country_iso, year).await?;
            let cname = clean_country_name(&label_iso(&country_iso));
            if summary.flow_count == 0
                && summary.total_incoming_usd <= 0.0
                && summary.top_donors.is_empty()
                && summary.top_recipients.is_empty()
            {
                return Ok(ToolOutcome {
                    id: None,
                    name: "get_funding_and_players".into(),
                    response_json: json!({
                        "no_data": true,
                        "message": format!("No UN OCHA FTS humanitarian funding data is available for {cname} in {year}.")
                    }),
                    visuals: vec![],
                    citations: vec![],
                });
            }

            let citation = SourceCitation {
                source: "UN OCHA FTS".into(),
                dataset: "Financial Tracking Service Public API v1".into(),
                period: year.to_string(),
                url: summary.source_url.clone(),
            };

            let viz_type = args
                .get("viz_type")
                .and_then(Value::as_str)
                .unwrap_or("sankey");

            // Emit ONLY the single visual requested (sankey, treemap, players, or kpi)
            let mut visuals = Vec::new();
            match viz_type {
                "kpi" => {
                    let top_plan = summary.related_plans.first();
                    visuals.push(VisualBlock::KpiStrip {
                        id: Uuid::new_v4().to_string(),
                        title: format!("Humanitarian Funding Summary — {cname} ({year})"),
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
                                sublabel: top_plan.map(|p| clean_plan_name(&p.name)),
                                tone: Some("sky".into()),
                            },
                            KpiItem {
                                label: "Appeal Coverage".into(),
                                value: top_plan
                                    .map(|p| format!("{:.1}%", p.coverage_pct))
                                    .unwrap_or_else(|| "N/A".into()),
                                delta: None,
                                sublabel: top_plan
                                    .map(|p| format!("Funded: {}", format_usd(p.funding_usd))),
                                tone: Some("rose".into()),
                            },
                        ],
                        citation: citation.clone(),
                    });
                }
                "treemap" if !summary.top_recipients.is_empty() => {
                    visuals.push(VisualBlock::Treemap {
                        id: Uuid::new_v4().to_string(),
                        act_label: Some("PLAYERS · FUNDING SHARE TREEMAP".into()),
                        title: format!("Implementing Agency Funding Share in {cname} ({year})"),
                        subtitle: Some("Proportional USD funding received across UN agencies & NGOs".into()),
                        items: summary
                            .top_recipients
                            .iter()
                            .map(|r| TreemapItem {
                                name: r.name.clone(),
                                value: r.amount_usd,
                                iso3: None,
                                category: Some("Agency".into()),
                            })
                            .collect(),
                        unit: "usd".into(),
                        citation: citation.clone(),
                    });
                }
                "players" => {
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
                }
                _ => {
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
                }
            }

            return Ok(ToolOutcome {
                id: None,
                name: "get_funding_and_players".into(),
                response_json: serde_json::to_value(&summary)?,
                visuals,
                citations: vec![citation],
            });
        }

        // Global Humanitarian Response Plans overview (with verified FTS groupby=plan funding join)
        let all_plans = self.fts.fetch_plans_for_year(year).await?;
        let total_required_usd: f64 = all_plans.iter().map(|p| p.requirements_usd).sum();
        let total_funded_usd: f64 = all_plans.iter().map(|p| p.funding_usd).sum();
        let total_gap_usd = (total_required_usd - total_funded_usd).max(0.0);
        let global_coverage_pct = if total_required_usd > 0.0 {
            (total_funded_usd / total_required_usd) * 100.0
        } else {
            0.0
        };

        let top_plans = pick_major_plans(&all_plans);

        let citation = SourceCitation {
            source: "UN OCHA FTS".into(),
            dataset: "Response Plans + Live Flow Funding API v1".into(),
            period: year.to_string(),
            url: format!("https://api.hpc.tools/v1/public/plan/year/{year}"),
        };

        let items: Vec<FundingGapItem> = top_plans
            .iter()
            .map(|p| FundingGapItem {
                name: p.name.clone(),
                short_name: clean_plan_name(&p.name),
                countries: p.countries.clone(),
                required_usd: p.requirements_usd,
                funded_usd: p.funding_usd,
                gap_usd: (p.requirements_usd - p.funding_usd).max(0.0),
                coverage_pct: (p.coverage_pct * 10.0).round() / 10.0,
            })
            .collect();

        let lowest = items
            .iter()
            .min_by(|a, b| a.coverage_pct.total_cmp(&b.coverage_pct));
        let highest = items
            .iter()
            .max_by(|a, b| a.coverage_pct.total_cmp(&b.coverage_pct));

        let headline = match (lowest, highest) {
            (Some(lo), Some(hi)) => format!(
                "Only {global_coverage_pct:.1}% of {year} global appeals are funded ({} gap)—spanning {:.0}% in {} down to {:.0}% in {}",
                format_usd(total_gap_usd),
                hi.coverage_pct,
                hi.short_name,
                lo.coverage_pct,
                lo.short_name,
            ),
            _ => format!(
                "Only {global_coverage_pct:.1}% of {year} humanitarian appeal requirements are funded ({} unmet gap)",
                format_usd(total_gap_usd)
            ),
        };

        let gap_visual = VisualBlock::FundingGapBars {
            id: Uuid::new_v4().to_string(),
            act_label: Some("ACT IV · FUNDING REALITY & ACTION".into()),
            title: headline,
            subtitle: format!(
                "Largest {year} UN-coordinated appeals, plus the best- and worst-funded major ones. Red highlights critically underfunded appeals (<40% covered); dashed line marks the {global_coverage_pct:.1}% global average."
            ),
            global_coverage_pct: (global_coverage_pct * 10.0).round() / 10.0,
            total_required_usd,
            total_funded_usd,
            total_gap_usd,
            items: items.clone(),
            citation: citation.clone(),
        };

        Ok(ToolOutcome {
            id: None,
            name: "get_funding_and_players".into(),
            response_json: json!({
                "year": year,
                "global_required_usd": total_required_usd,
                "global_funded_usd": total_funded_usd,
                "global_coverage_pct": global_coverage_pct,
                "plans": items
            }),
            visuals: vec![gap_visual],
            citations: vec![citation],
        })
    }

    async fn tool_context_updates(&self, args: &Value) -> AppResult<ToolOutcome> {
        let query = args.get("query").and_then(Value::as_str).unwrap_or("refugees");
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(6) as usize;

        let (items, source_name, url) = self.context.fetch_updates(query, limit).await?;
        if items.is_empty() {
            return Ok(ToolOutcome {
                id: None,
                name: "get_context_updates".into(),
                response_json: json!({
                    "no_data": true,
                    "query": query,
                    "message": format!("No recent humanitarian situation reports matched '{query}'.")
                }),
                visuals: vec![],
                citations: vec![],
            });
        }

        let citation = SourceCitation {
            source: source_name,
            dataset: "Live Situation Reports & News".into(),
            period: "Latest".into(),
            url,
        };

        let feed = VisualBlock::ContextFeed {
            id: Uuid::new_v4().to_string(),
            act_label: None,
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

    /// Combines UNHCR refugee hosting totals with World Bank population & GDP per capita
    /// to expose the Host Capacity Paradox (who absorbs the highest burden per resident & per $1B GDP).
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

        let mut enriched: Vec<(String, String, i64, f64, f64, f64, f64)> = Vec::new();
        for (iso, name, displaced) in candidates.drain(..) {
            let Some(m) = macro_map.get(&iso) else {
                continue;
            };
            let Some(pop) = m.population.filter(|&p| p > 0.0) else {
                continue;
            };
            let Some(gdp_pc) = m.gdp_per_capita_usd.filter(|&g| g > 0.0) else {
                continue;
            };
            let per_1000 = (displaced as f64 / pop) * 1000.0;
            let total_gdp_billions = (pop * gdp_pc) / 1_000_000_000.0;
            let per_1b_gdp = if total_gdp_billions > 0.0 {
                displaced as f64 / total_gdp_billions
            } else {
                0.0
            };
            enriched.push((iso, clean_country_name(&name), displaced, pop, per_1000, gdp_pc, per_1b_gdp));
        }

        enriched.sort_by(|a, b| b.4.total_cmp(&a.4));

        // Compute striking verified comparison: highest per-$1B-GDP low-income host vs USA (or wealthiest host)
        let peak_econ_strain = enriched
            .iter()
            .filter(|r| r.5 < 10_000.0)
            .max_by(|a, b| a.6.total_cmp(&b.6));
        let richest_host = enriched
            .iter()
            .find(|r| r.0 == "USA")
            .or_else(|| enriched.iter().max_by(|a, b| a.5.total_cmp(&b.5)));

        let matrix_title = match (peak_econ_strain, richest_host) {
            (Some(lo), Some(hi)) if hi.6 > 0.0 => {
                let mult = (lo.6 / hi.6).round() as i64;
                let hi_label = if hi.1 == "United States" || hi.1 == "United Kingdom" {
                    format!("the {}", hi.1)
                } else {
                    hi.1.clone()
                };
                format!(
                    "{} carries {mult}× more refugees per $1B of GDP than {hi_label}—low-income neighbors absorb the heaviest strain",
                    lo.1
                )
            }
            _ => format!("Low-income neighboring countries host far more refugees per capita than wealthy nations ({year})"),
        };

        let citation = SourceCitation {
            source: "UNHCR + World Bank".into(),
            dataset: "Host Capacity (Population SP.POP.TOTL & GDP NY.GDP.PCAP.CD)".into(),
            period: year.to_string(),
            url: if wb_url.is_empty() { unhcr_url } else { wb_url },
        };

        let points: Vec<ScatterPoint> = enriched
            .iter()
            .map(|(iso, name, disp, _pop, per_1000, gdp_pc, per_1b)| {
                let group = if *gdp_pc < 10_000.0 && *per_1000 >= 25.0 {
                    "strain"
                } else if *gdp_pc >= 25_000.0 {
                    "high_income"
                } else {
                    "moderate"
                };
                ScatterPoint {
                    name: name.clone(),
                    iso3: iso.clone(),
                    x: gdp_pc.round(),
                    y: (per_1000 * 10.0).round() / 10.0,
                    size: *disp as f64,
                    group: group.into(),
                    metric_note: format!(
                        "{} hosted · {:.0} per $1B GDP",
                        format_compact(*disp),
                        per_1b
                    ),
                }
            })
            .collect();

        let scatter = VisualBlock::ScatterMatrix {
            id: Uuid::new_v4().to_string(),
            act_label: Some("ACT III · THE HOST CAPACITY PARADOX".into()),
            title: matrix_title.clone(),
            subtitle: format!(
                "Major host countries ({year}): GDP per capita (log scale) vs. cross-border displaced per 1,000 residents. Bubble area reflects total hosted population."
            ),
            x_label: "Host GDP per Capita (USD · Log Scale)".into(),
            y_label: "Displaced Hosted per 1,000 Residents".into(),
            x_log: true,
            x_threshold: 10_000.0,
            y_threshold: 25.0,
            quadrant_callout: "EXTREME LOCAL STRAIN · Low Income + High Per-Capita Hosting".into(),
            points,
            citation: citation.clone(),
        };

        let rows: Vec<Map<String, Value>> = enriched
            .iter()
            .map(|(iso, name, disp, pop, per_1000, gdp, per_1b)| {
                let mut m = Map::new();
                m.insert("country".into(), json!(name));
                m.insert("iso3".into(), json!(iso));
                m.insert("displaced_hosted".into(), json!(disp));
                m.insert("host_population".into(), json!(pop.round() as i64));
                m.insert("per_1000_residents".into(), json!((per_1000 * 10.0).round() / 10.0));
                m.insert("gdp_per_capita".into(), json!(gdp.round()));
                m.insert("per_1b_gdp".into(), json!(per_1b.round() as i64));
                m
            })
            .collect();

        if enriched.is_empty() {
            return Ok(ToolOutcome {
                id: None,
                name: "get_host_burden_metrics".into(),
                response_json: json!({
                    "no_data": true,
                    "message": format!("No combined UNHCR + World Bank host capacity data is available for {year} with the requested countries.")
                }),
                visuals: vec![],
                citations: vec![],
            });
        }

        let viz_type = args
            .get("viz_type")
            .and_then(Value::as_str)
            .unwrap_or("scatter");

        let single_visual = match viz_type {
            "table" => VisualBlock::Table {
                id: Uuid::new_v4().to_string(),
                title: format!("Host Country Capacity & Per-Capita Burden ({year})"),
                subtitle: Some("Sorted by displaced people hosted per 1,000 host inhabitants".into()),
                columns: vec![
                    TableColumn { key: "country".into(), label: "Host Country".into(), align: "left".into(), format: "text".into() },
                    TableColumn { key: "displaced_hosted".into(), label: "Displaced Hosted".into(), align: "right".into(), format: "number".into() },
                    TableColumn { key: "per_1000_residents".into(), label: "Per 1,000 Residents".into(), align: "right".into(), format: "number".into() },
                    TableColumn { key: "gdp_per_capita".into(), label: "GDP / Capita".into(), align: "right".into(), format: "currency".into() },
                    TableColumn { key: "per_1b_gdp".into(), label: "Per $1B GDP".into(), align: "right".into(), format: "number".into() },
                ],
                rows: rows.clone(),
                citation: citation.clone(),
            },
            "bar" => {
                let top_bar: Vec<_> = enriched.iter().take(12).collect();
                VisualBlock::Chart {
                    id: Uuid::new_v4().to_string(),
                    act_label: Some("HOST BURDEN · PER-CAPITA RANKING".into()),
                    title: matrix_title,
                    subtitle: Some(format!("Cross-border displaced hosted per 1,000 inhabitants ({year})")),
                    chart_type: "horizontal_bar".into(),
                    categories: top_bar.iter().map(|r| r.1.clone()).collect(),
                    series: vec![ChartSeries {
                        name: "Per 1,000 residents".into(),
                        data: top_bar.iter().map(|r| (r.4 * 10.0).round() / 10.0).collect(),
                        stack: None,
                        color: Some("#dc2626".into()),
                    }],
                    unit: "people".into(),
                    annotations: vec![],
                    direct_labels: true,
                    citation: citation.clone(),
                }
            }
            _ => scatter,
        };

        Ok(ToolOutcome {
            id: None,
            name: "get_host_burden_metrics".into(),
            response_json: json!({ "year": year, "viz_type": viz_type, "host_burden": rows }),
            visuals: vec![single_visual],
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

            if ranked.is_empty() {
                return Ok(ToolOutcome {
                    id: None,
                    name: "get_unrwa_and_idmc".into(),
                    response_json: json!({
                        "no_data": true,
                        "message": format!("No {dataset} country data is available for {year_to}.")
                    }),
                    visuals: vec![],
                    citations: vec![],
                });
            }

            let citation = SourceCitation {
                source: source_label.into(),
                dataset: metric_title.into(),
                period: year_to.to_string(),
                url,
            };

            let chart = VisualBlock::Chart {
                id: Uuid::new_v4().to_string(),
                act_label: None,
                title: format!("{metric_title} by Country ({year_to})"),
                subtitle: None,
                chart_type: "horizontal_bar".into(),
                categories: ranked.iter().map(|r| r.1.clone()).collect(),
                series: vec![ChartSeries {
                    name: if is_unrwa { "UNRWA Refugees".into() } else { "Conflict IDPs".into() },
                    data: ranked.iter().map(|r| r.2 as f64).collect(),
                    stack: None,
                    color: Some(if is_unrwa { "#0284c7".into() } else { "#dc2626".into() }),
                }],
                unit: "people".into(),
                annotations: vec![],
                direct_labels: true,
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

            return Ok(ToolOutcome {
                id: None,
                name: "get_unrwa_and_idmc".into(),
                response_json: json!({ "dataset": dataset, "year": year_to, "countries": rows }),
                visuals: vec![chart],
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
        if by_year.values().all(|&v| v == 0) {
            return Ok(no_data(
                "get_unrwa_and_idmc",
                format!("No {} data is available for {scope} ({year_from}–{year_to}).", dataset.to_uppercase()),
            ));
        }
        let citation = SourceCitation {
            source: source_label.into(),
            dataset: metric_title.into(),
            period: format!("{year_from}–{year_to}"),
            url,
        };

        let chart = VisualBlock::Chart {
            id: Uuid::new_v4().to_string(),
            act_label: None,
            title: format!("{metric_title} — {scope} ({year_from}–{year_to})"),
            subtitle: None,
            chart_type: "area".into(),
            categories: by_year.keys().map(|y| y.to_string()).collect(),
            series: vec![ChartSeries {
                name: if is_unrwa { "UNRWA Refugees".into() } else { "Conflict IDPs (IDMC)".into() },
                data: by_year.values().map(|&v| v as f64).collect(),
                stack: None,
                color: Some(if is_unrwa { "#0284c7".into() } else { "#dc2626".into() }),
            }],
            unit: "people".into(),
            annotations: vec![],
            direct_labels: true,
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

        if points.is_empty() {
            return Ok(ToolOutcome {
                id: None,
                name: "get_eu_asylum_monthly".into(),
                response_json: json!({
                    "no_data": true,
                    "message": format!("No Eurostat monthly asylum data is available for {geo_label} since {since}.")
                }),
                visuals: vec![],
                citations: vec![],
            });
        }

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

        let chart = VisualBlock::Chart {
            id: Uuid::new_v4().to_string(),
            act_label: None,
            title: format!("Monthly First-Time Asylum Applications — {geo_label}"),
            subtitle: Some(format!(
                "High-frequency Eurostat monthly tracking ({period_str} · total {} claims)",
                format_compact(total_window)
            )),
            chart_type: "area".into(),
            categories: points.iter().map(|p| p.month.clone()).collect(),
            series: vec![ChartSeries {
                name: "First-Time Applicants".into(),
                data: points.iter().map(|p| p.applicants as f64).collect(),
                stack: None,
                color: Some("#0284c7".into()),
            }],
            unit: "claims".into(),
            annotations: vec![],
            direct_labels: false,
            citation: citation.clone(),
        };

        Ok(ToolOutcome {
            id: None,
            name: "get_eu_asylum_monthly".into(),
            response_json: json!({
                "geo": geo_label,
                "period": period_str,
                "total": total_window,
                "monthly": points
            }),
            visuals: vec![chart],
            citations: vec![citation],
        })
    }

    /// Searches real-time global media via GDELT 2.0 DOC API (or reports no_data honestly).
    async fn tool_search_global_media(&self, args: &Value) -> AppResult<ToolOutcome> {
        let query = args.get("query").and_then(Value::as_str).unwrap_or("refugees");
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(8) as usize;

        let (mut items, mut url) = self.gdelt.search_articles(query, limit).await?;
        let mut source = "GDELT 2.0 Global Media".to_string();

        if items.is_empty() {
            let (fallback, fb_src, fb_url) = self.context.fetch_updates(query, limit).await?;
            items = fallback;
            source = fb_src;
            url = fb_url;
        }

        if items.is_empty() {
            return Ok(ToolOutcome {
                id: None,
                name: "search_global_media".into(),
                response_json: json!({
                    "no_data": true,
                    "query": query,
                    "message": format!("No live global media articles matched '{query}'.")
                }),
                visuals: vec![],
                citations: vec![],
            });
        }

        let citation = SourceCitation {
            source,
            dataset: "Real-Time Global Media & Policy Monitor".into(),
            period: "Latest".into(),
            url,
        };

        let feed = VisualBlock::ContextFeed {
            id: Uuid::new_v4().to_string(),
            act_label: None,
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

    /// Queries OCHA HDX HAPI v2 3W Operational Presence (honestly reports if unconfigured or no data).
    async fn tool_field_presence_3w(&self, args: &Value) -> AppResult<ToolOutcome> {
        let iso = clean_iso(args.get("country_iso3"))
            .ok_or_else(|| AppError::BadRequest("country_iso3 is required".into()))?;
        let cname = clean_country_name(&label_iso(&iso));

        if !self.hapi.is_configured() {
            return Ok(ToolOutcome {
                id: None,
                name: "get_field_presence_3w".into(),
                response_json: json!({
                    "no_data": true,
                    "message": format!("OCHA HDX HAPI 3W Operational Presence data is not enabled (set HDX_HAPI_EMAIL in .env to query 3W field presence for {cname}).")
                }),
                visuals: vec![],
                citations: vec![],
            });
        }

        let (orgs, url) = self.hapi.fetch_operational_presence(&iso).await?;
        if orgs.is_empty() {
            return Ok(ToolOutcome {
                id: None,
                name: "get_field_presence_3w".into(),
                response_json: json!({
                    "no_data": true,
                    "message": format!("No OCHA HDX HAPI 3W operational presence records are available for {cname}.")
                }),
                visuals: vec![],
                citations: vec![],
            });
        }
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

fn no_data(tool: &str, message: String) -> ToolOutcome {
    ToolOutcome {
        id: None,
        name: tool.into(),
        response_json: json!({ "no_data": true, "message": message }),
        visuals: vec![],
        citations: vec![],
    }
}

/// The 14 largest appeals, plus the best- and worst-funded major ones if they are smaller than that.
/// Expects `plans` sorted by requirements, largest first.
fn pick_major_plans(plans: &[PlanSummary]) -> Vec<PlanSummary> {
    let mut major: Vec<&PlanSummary> = plans
        .iter()
        .filter(|p| p.requirements_usd >= 250_000_000.0)
        .collect();
    if major.len() < 8 {
        major = plans.iter().take(12).collect();
    }
    let by_coverage = |a: &&&PlanSummary, b: &&&PlanSummary| a.coverage_pct.total_cmp(&b.coverage_pct);
    let extremes = [
        major.iter().min_by(by_coverage).copied(),
        major.iter().max_by(by_coverage).copied(),
    ];
    major.truncate(14);
    for plan in extremes.into_iter().flatten() {
        if !major.iter().any(|p| p.id == plan.id) {
            major.push(plan);
        }
    }
    major.into_iter().cloned().collect()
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

fn clean_country_name(raw: &str) -> String {
    match raw {
        "Venezuela (Bolivarian Republic of)" => "Venezuela".into(),
        "Syrian Arab Rep." | "Syrian Arab Republic" => "Syria".into(),
        "Iran (Islamic Republic of)" | "Iran (Islamic Rep. of)" => "Iran".into(),
        "United States of America" => "United States".into(),
        "United Kingdom of Great Britain and Northern Ireland" => "United Kingdom".into(),
        "Democratic Republic of the Congo" | "Dem. Rep. of the Congo" => "DR Congo".into(),
        "United Republic of Tanzania" => "Tanzania".into(),
        "Russian Federation" => "Russia".into(),
        "Republic of Moldova" => "Moldova".into(),
        other => other.split(" (").next().unwrap_or(other).trim().to_string(),
    }
}

/// Maps ISO3 codes to exact `world-atlas/countries-110m.json` feature names for Choropleth shading.
fn iso3_to_world_atlas_name(iso3: &str, fallback: &str) -> String {
    match iso3.trim().to_uppercase().as_str() {
        "USA" => "United States of America".into(),
        "GBR" => "United Kingdom".into(),
        "TUR" => "Turkey".into(),
        "SYR" => "Syria".into(),
        "IRN" => "Iran".into(),
        "VEN" => "Venezuela".into(),
        "RUS" => "Russia".into(),
        "COD" => "Dem. Rep. Congo".into(),
        "COG" => "Congo".into(),
        "SSD" => "S. Sudan".into(),
        "CAF" => "Central African Rep.".into(),
        "TZA" => "Tanzania".into(),
        "PSE" => "Palestine".into(),
        "MDA" => "Moldova".into(),
        "VNM" => "Vietnam".into(),
        "KOR" => "South Korea".into(),
        "PRK" => "North Korea".into(),
        "BIH" => "Bosnia and Herz.".into(),
        "DOM" => "Dominican Rep.".into(),
        "CIV" => "Côte d'Ivoire".into(),
        "CZE" => "Czechia".into(),
        "SRB" => "Serbia".into(),
        "MKD" => "Macedonia".into(),
        "LAO" => "Laos".into(),
        "ESH" => "W. Sahara".into(),
        "GNQ" => "Eq. Guinea".into(),
        "SWZ" => "eSwatini".into(),
        "SLB" => "Solomon Is.".into(),
        "BRN" => "Brunei".into(),
        _ => clean_country_name(fallback),
    }
}

fn clean_plan_name(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.contains("opt") || lower.contains("occupied palestinian") {
        return "OPT Flash Appeal".into();
    }
    if lower.contains("3rp") || (lower.contains("syrian") && lower.contains("regional")) {
        return "Syria Regional (3RP)".into();
    }
    if lower.contains("syrian") {
        return "Syria HNRP".into();
    }
    if lower.contains("south sudan") {
        return "South Sudan HNRP".into();
    }
    if lower.contains("sudan") && lower.contains("regional") {
        return "Sudan Regional RRP".into();
    }
    if lower.contains("sudan") {
        return "Sudan HNRP".into();
    }
    if lower.contains("ukraine") && lower.contains("regional") {
        return "Ukraine Regional RRP".into();
    }
    if lower.contains("ukraine") {
        return "Ukraine HNRP".into();
    }
    if lower.contains("congo") || lower.contains("rdc") {
        return "DR Congo HNRP".into();
    }
    if lower.contains("yemen") {
        return "Yemen HNRP".into();
    }
    if lower.contains("afghanistan") {
        return "Afghanistan HNRP".into();
    }
    if lower.contains("tchad") || lower.contains("chad") {
        return "Chad HNRP".into();
    }
    if lower.contains("venezuela") && lower.contains("rmrp") {
        return "Venezuela RMRP".into();
    }
    if lower.contains("venezuela") {
        return "Venezuela HRP".into();
    }
    if lower.contains("myanmar") {
        return "Myanmar HNRP".into();
    }
    if lower.contains("haiti") || lower.contains("haïti") {
        return "Haiti HNRP".into();
    }
    if lower.contains("somalia") {
        return "Somalia HNRP".into();
    }
    if lower.contains("uganda") {
        return "Uganda Refugee Plan".into();
    }
    if lower.contains("ethiopia") {
        return "Ethiopia HNRP".into();
    }
    if lower.contains("lebanon") {
        return "Lebanon Flash Appeal".into();
    }
    if lower.contains("mozambique") {
        return "Mozambique HNRP".into();
    }
    shorten_org(raw)
}

fn human_tool_label(fc: &FunctionCall) -> String {
    match fc.name.as_str() {
        "resolve_locations" => format!(
            "Resolving location '{}'",
            fc.args.get("query").and_then(Value::as_str).unwrap_or("")
        ),
        "get_population_stats" => "Querying UNHCR population statistics".into(),
        "compare_countries" => "Comparing multi-year country trajectories (UNHCR)".into(),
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

    #[test]
    fn major_plans_keep_the_worst_funded_one() {
        let plan = |i: usize, coverage_pct: f64| PlanSummary {
            id: i.to_string(),
            name: format!("Plan {i}"),
            year: 2026,
            requirements_usd: 3_000_000_000.0 - i as f64 * 100_000_000.0,
            funding_usd: 0.0,
            coverage_pct,
            countries: vec![],
        };
        let mut plans: Vec<PlanSummary> = (0..20).map(|i| plan(i, 50.0 + i as f64 / 10.0)).collect();
        plans[18].coverage_pct = 14.6;
        plans[19].coverage_pct = 90.0;

        let picked = pick_major_plans(&plans);
        assert_eq!(picked.len(), 16);
        assert!(picked.iter().any(|p| p.id == "18"));
        assert!(picked.iter().any(|p| p.id == "19"));
    }
}

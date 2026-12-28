use std::collections::BTreeMap;

use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    AppState,
    connectors::unhcr::{Corridor, UnhcrQuery},
    error::AppResult,
    models::{FlowArc, SourceCitation},
};

pub async fn global_overview(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let visuals = state.orchestrator.build_global_overview().await?;
    Ok(Json(json!({
        "title": "Global Forced Displacement — 360° Live Snapshot",
        "visuals": visuals,
    })))
}

#[derive(Debug, Deserialize)]
pub struct CorridorsParams {
    pub year: Option<i64>,
    pub coo: Option<String>,
    pub coa: Option<String>,
    pub limit: Option<usize>,
}

pub async fn corridors_by_year(
    State(state): State<AppState>,
    Query(params): Query<CorridorsParams>,
) -> AppResult<Json<Value>> {
    let latest = state.orchestrator.unhcr.fetch_latest_year().await;
    let year = params.year.unwrap_or(latest);
    let coo = params
        .coo
        .map(|s| s.trim().to_uppercase())
        .filter(|s| s.len() == 3);
    let coa = params
        .coa
        .map(|s| s.trim().to_uppercase())
        .filter(|s| s.len() == 3);
    let limit = params.limit.unwrap_or(80).clamp(10, 150);

    let (corridors, url) = state
        .orchestrator
        .unhcr
        .fetch_corridors(coo, coa, year)
        .await?;
    let total_displaced: i64 = corridors.iter().map(|c| c.people).sum();
    let flows: Vec<FlowArc> = corridors
        .iter()
        .take(limit)
        .filter_map(Corridor::to_arc)
        .collect();

    let citation = SourceCitation {
        source: "UNHCR".into(),
        dataset: "Origin-to-Asylum Corridor Matrix".into(),
        period: year.to_string(),
        url,
    };

    Ok(Json(json!({
        "year": year,
        "total_displaced": total_displaced,
        "flows": flows,
        "citation": citation,
    })))
}

pub async fn corridors_timeline(State(state): State<AppState>) -> AppResult<Json<Value>> {
    let latest = state.orchestrator.unhcr.fetch_latest_year().await;
    let start = (latest - 18).max(1975);
    let q = UnhcrQuery {
        year_from: Some(start),
        year_to: Some(latest),
        limit: 1000,
        ..Default::default()
    };
    let (records, _) = state.orchestrator.unhcr.fetch_population(&q).await?;

    let mut by_year: BTreeMap<i64, (i64, i64, i64)> = BTreeMap::new();
    for r in records {
        let e = by_year.entry(r.year).or_insert((0, 0, 0));
        e.0 += r.refugees;
        e.1 += r.asylum_seekers;
        e.2 += r.oip;
    }

    let years: Vec<Value> = by_year
        .into_iter()
        .map(|(year, (refugees, asylum_seekers, oip))| {
            json!({
                "year": year,
                "refugees": refugees,
                "asylum_seekers": asylum_seekers,
                "oip": oip,
                "total": refugees + asylum_seekers + oip,
            })
        })
        .collect();

    Ok(Json(json!({
        "latest_year": latest,
        "years": years,
    })))
}

use std::collections::{BTreeMap, HashMap};

use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    AppState,
    connectors::unhcr::UnhcrQuery,
    db::countries::{coords_for_iso3, name_for_iso3},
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

    let q = UnhcrQuery {
        coo: coo.clone(),
        coa: coa.clone(),
        coo_all: coo.is_none(),
        coa_all: coa.is_none(),
        year: Some(year),
        limit: 10000,
        ..Default::default()
    };

    let (records, url) = state.orchestrator.unhcr.fetch_population(&q).await?;

    let mut pair_totals: HashMap<(String, String), (String, String, i64)> = HashMap::new();
    let mut total_displaced: i64 = 0;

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
        let val = r.refugees + r.asylum_seekers + r.oip;
        if val <= 0 {
            continue;
        }
        total_displaced += val;
        let from_name = r
            .coo_name
            .unwrap_or_else(|| name_for_iso3(&from_iso).unwrap_or(&from_iso).to_string());
        let to_name = r
            .coa_name
            .unwrap_or_else(|| name_for_iso3(&to_iso).unwrap_or(&to_iso).to_string());
        let entry = pair_totals
            .entry((from_iso, to_iso))
            .or_insert((from_name, to_name, 0));
        entry.2 += val;
    }

    let mut ranked: Vec<(String, String, String, String, i64)> = pair_totals
        .into_iter()
        .map(|((fi, ti), (fnm, tnm, val))| (fi, fnm, ti, tnm, val))
        .collect();
    ranked.sort_by(|a, b| b.4.cmp(&a.4));
    ranked.truncate(limit);

    let flows: Vec<FlowArc> = ranked
        .into_iter()
        .filter_map(|(fi, fnm, ti, tnm, val)| {
            let fc = coords_for_iso3(&fi)?;
            let tc = coords_for_iso3(&ti)?;
            Some(FlowArc {
                from_name: fnm,
                from_iso3: fi,
                from_coords: fc,
                to_name: tnm,
                to_iso3: ti,
                to_coords: tc,
                value: val,
                metric: "Refugees, Asylum-Seekers & OIP".into(),
            })
        })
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

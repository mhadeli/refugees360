use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// Flexibly deserialize numbers that humanitarian APIs may return as integers, floats, strings, "-", or null.
pub fn de_flexible_i64<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Option::<Value>::deserialize(deserializer)?;
    Ok(match val {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f.round() as i64))
            .unwrap_or(0),
        Some(Value::String(s)) => {
            let cleaned = s.trim().replace(',', "");
            cleaned
                .parse::<i64>()
                .or_else(|_| cleaned.parse::<f64>().map(|f| f.round() as i64))
                .unwrap_or(0)
        }
        _ => 0,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceCitation {
    pub source: String,
    pub dataset: String,
    pub period: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KpiItem {
    pub label: String,
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sublabel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<String>, // "neutral" | "amber" | "emerald" | "rose" | "sky"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartSeries {
    pub name: String,
    pub data: Vec<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SankeyNode {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SankeyLink {
    pub source: String,
    pub target: String,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlowArc {
    pub from_name: String,
    pub from_iso3: String,
    pub from_coords: [f64; 2], // [lon, lat]
    pub to_name: String,
    pub to_iso3: String,
    pub to_coords: [f64; 2], // [lon, lat]
    pub value: i64,
    pub metric: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableColumn {
    pub key: String,
    pub label: String,
    pub align: String,  // "left" | "right"
    pub format: String, // "text" | "number" | "currency" | "percent"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityCard {
    pub name: String,
    pub role: String,
    pub primary_metric: String,
    pub secondary_metric: Option<String>,
    pub tags: Vec<String>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextBrief {
    pub title: String,
    pub source: String,
    pub published: String,
    pub summary: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChartAnnotation {
    pub x: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditorialInsight {
    pub tag: String,
    pub headline: String,
    pub evidence: String,
    pub action: String,
    pub confidence: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScatterPoint {
    pub name: String,
    pub iso3: String,
    pub x: f64,     // e.g. GDP per capita USD
    pub y: f64,     // e.g. Displaced per 1,000 residents
    pub size: f64,  // e.g. Total displaced hosted
    pub group: String, // "strain" | "moderate" | "high_income"
    pub metric_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundingGapItem {
    pub name: String,
    pub short_name: String,
    pub countries: Vec<String>,
    pub required_usd: f64,
    pub funded_usd: f64,
    pub gap_usd: f64,
    pub coverage_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreemapItem {
    pub name: String,
    pub value: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iso3: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChoroplethItem {
    pub iso3: String,
    pub name: String,
    pub map_name: String,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VisualBlock {
    HeroBriefing {
        id: String,
        kicker: String,
        headline: String,
        subheadline: String,
        primary_stat: String,
        primary_label: String,
        supporting_stats: Vec<KpiItem>,
        insights: Vec<EditorialInsight>,
        citation: SourceCitation,
    },
    PopulationPyramid {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        act_label: Option<String>,
        title: String,
        subtitle: Option<String>,
        cohorts: Vec<String>,
        female: Vec<i64>,
        male: Vec<i64>,
        female_total: i64,
        male_total: i64,
        children_total: i64,
        total: i64,
        preferred_view: String, // "pyramid" | "bar" | "gender_split"
        citation: SourceCitation,
    },
    Treemap {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        act_label: Option<String>,
        title: String,
        subtitle: Option<String>,
        items: Vec<TreemapItem>,
        unit: String,
        citation: SourceCitation,
    },
    ChoroplethMap {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        act_label: Option<String>,
        title: String,
        subtitle: Option<String>,
        metric_label: String,
        unit: String,
        items: Vec<ChoroplethItem>,
        citation: SourceCitation,
    },
    KpiStrip {
        id: String,
        title: String,
        items: Vec<KpiItem>,
        citation: SourceCitation,
    },
    Chart {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        act_label: Option<String>,
        title: String,
        subtitle: Option<String>,
        chart_type: String, // "line" | "bar" | "horizontal_bar" | "stacked_bar" | "area" | "pie"
        categories: Vec<String>,
        series: Vec<ChartSeries>,
        unit: String, // "people" | "usd" | "percent" | "claims"
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        annotations: Vec<ChartAnnotation>,
        #[serde(default)]
        direct_labels: bool,
        citation: SourceCitation,
    },
    ScatterMatrix {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        act_label: Option<String>,
        title: String,
        subtitle: String,
        x_label: String,
        y_label: String,
        x_log: bool,
        x_threshold: f64,
        y_threshold: f64,
        quadrant_callout: String,
        points: Vec<ScatterPoint>,
        citation: SourceCitation,
    },
    FundingGapBars {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        act_label: Option<String>,
        title: String,
        subtitle: String,
        global_coverage_pct: f64,
        total_required_usd: f64,
        total_funded_usd: f64,
        total_gap_usd: f64,
        items: Vec<FundingGapItem>,
        citation: SourceCitation,
    },
    Sankey {
        id: String,
        title: String,
        subtitle: Option<String>,
        nodes: Vec<SankeyNode>,
        links: Vec<SankeyLink>,
        unit: String,
        citation: SourceCitation,
    },
    FlowMap {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        act_label: Option<String>,
        title: String,
        subtitle: Option<String>,
        flows: Vec<FlowArc>,
        citation: SourceCitation,
    },
    Table {
        id: String,
        title: String,
        subtitle: Option<String>,
        columns: Vec<TableColumn>,
        rows: Vec<serde_json::Map<String, Value>>,
        citation: SourceCitation,
    },
    EntityList {
        id: String,
        title: String,
        subtitle: Option<String>,
        entities: Vec<EntityCard>,
        citation: SourceCitation,
    },
    ContextFeed {
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        act_label: Option<String>,
        title: String,
        items: Vec<ContextBrief>,
        citation: SourceCitation,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum ChatStreamEvent {
    Status {
        message: String,
    },
    ToolCall {
        name: String,
        label: String,
    },
    Visual {
        block: VisualBlock,
    },
    Answer {
        markdown: String,
        follow_ups: Vec<String>,
        citations: Vec<SourceCitation>,
    },
    Done {
        conversation_id: String,
        message_id: String,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationSummary {
    pub id: String,
    pub title: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredMessage {
    pub id: String,
    pub conversation_id: String,
    pub role: String,
    pub content: String,
    pub visuals: Vec<VisualBlock>,
    pub tools_used: Vec<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PinnedVisualRecord {
    pub id: String,
    pub title: String,
    pub visual: VisualBlock,
    pub created_at: i64,
}

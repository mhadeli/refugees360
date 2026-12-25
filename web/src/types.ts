export interface SourceCitation {
  source: string;
  dataset: string;
  period: string;
  url: string;
}

export interface KpiItem {
  label: string;
  value: string;
  delta?: string;
  sublabel?: string;
  tone?: 'neutral' | 'amber' | 'emerald' | 'rose' | 'sky';
}

export interface ChartSeries {
  name: string;
  data: number[];
  stack?: string;
  color?: string;
}

export interface SankeyNode {
  name: string;
}

export interface SankeyLink {
  source: string;
  target: string;
  value: number;
}

export interface FlowArc {
  from_name: string;
  from_iso3: string;
  from_coords: [number, number];
  to_name: string;
  to_iso3: string;
  to_coords: [number, number];
  value: number;
  metric: string;
}

export interface TableColumn {
  key: string;
  label: string;
  align: 'left' | 'right';
  format: 'text' | 'number' | 'currency' | 'percent';
}

export interface EntityCard {
  name: string;
  role: string;
  primary_metric: string;
  secondary_metric?: string;
  tags: string[];
  url?: string;
}

export interface ContextBrief {
  title: string;
  source: string;
  published: string;
  summary: string;
  url: string;
}

export interface ChartAnnotation {
  x: string;
  label: string;
}

export interface EditorialInsight {
  tag: string;
  headline: string;
  evidence: string;
  action: string;
  confidence: string;
}

export interface ScatterPoint {
  name: string;
  iso3: string;
  x: number;
  y: number;
  size: number;
  group: 'strain' | 'moderate' | 'high_income' | string;
  metric_note: string;
}

export interface FundingGapItem {
  name: string;
  short_name: string;
  countries: string[];
  required_usd: number;
  funded_usd: number;
  gap_usd: number;
  coverage_pct: number;
}

export interface TreemapItem {
  name: string;
  value: number;
  iso3?: string;
  category?: string;
}

export interface ChoroplethItem {
  iso3: string;
  name: string;
  map_name: string;
  value: number;
}

export type VisualBlock =
  | {
      type: 'hero_briefing';
      id: string;
      kicker: string;
      headline: string;
      subheadline: string;
      primary_stat: string;
      primary_label: string;
      supporting_stats: KpiItem[];
      insights: EditorialInsight[];
      citation: SourceCitation;
    }
  | {
      type: 'population_pyramid';
      id: string;
      act_label?: string;
      title: string;
      subtitle?: string;
      cohorts: string[];
      female: number[];
      male: number[];
      female_total: number;
      male_total: number;
      children_total: number;
      total: number;
      preferred_view: 'pyramid' | 'bar' | 'gender_split' | string;
      citation: SourceCitation;
    }
  | {
      type: 'treemap';
      id: string;
      act_label?: string;
      title: string;
      subtitle?: string;
      items: TreemapItem[];
      unit: string;
      citation: SourceCitation;
    }
  | {
      type: 'choropleth_map';
      id: string;
      act_label?: string;
      title: string;
      subtitle?: string;
      metric_label: string;
      unit: string;
      items: ChoroplethItem[];
      citation: SourceCitation;
    }
  | {
      type: 'kpi_strip';
      id: string;
      title: string;
      items: KpiItem[];
      citation: SourceCitation;
    }
  | {
      type: 'chart';
      id: string;
      act_label?: string;
      title: string;
      subtitle?: string;
      chart_type: 'line' | 'bar' | 'horizontal_bar' | 'stacked_bar' | 'area' | 'pie';
      categories: string[];
      series: ChartSeries[];
      unit: 'people' | 'usd' | 'percent' | 'claims';
      annotations?: ChartAnnotation[];
      direct_labels?: boolean;
      citation: SourceCitation;
    }
  | {
      type: 'scatter_matrix';
      id: string;
      act_label?: string;
      title: string;
      subtitle: string;
      x_label: string;
      y_label: string;
      x_log: boolean;
      x_threshold: number;
      y_threshold: number;
      quadrant_callout: string;
      points: ScatterPoint[];
      citation: SourceCitation;
    }
  | {
      type: 'funding_gap_bars';
      id: string;
      act_label?: string;
      title: string;
      subtitle: string;
      global_coverage_pct: number;
      total_required_usd: number;
      total_funded_usd: number;
      total_gap_usd: number;
      items: FundingGapItem[];
      citation: SourceCitation;
    }
  | {
      type: 'sankey';
      id: string;
      title: string;
      subtitle?: string;
      nodes: SankeyNode[];
      links: SankeyLink[];
      unit: string;
      citation: SourceCitation;
    }
  | {
      type: 'flow_map';
      id: string;
      act_label?: string;
      title: string;
      subtitle?: string;
      flows: FlowArc[];
      citation: SourceCitation;
    }
  | {
      type: 'table';
      id: string;
      title: string;
      subtitle?: string;
      columns: TableColumn[];
      rows: Record<string, unknown>[];
      citation: SourceCitation;
    }
  | {
      type: 'entity_list';
      id: string;
      title: string;
      subtitle?: string;
      entities: EntityCard[];
      citation: SourceCitation;
    }
  | {
      type: 'context_feed';
      id: string;
      act_label?: string;
      title: string;
      items: ContextBrief[];
      citation: SourceCitation;
    };

export type ChatStreamEvent =
  | { event: 'status'; message: string }
  | { event: 'tool_call'; name: string; label: string }
  | { event: 'visual'; block: VisualBlock }
  | {
      event: 'answer';
      markdown: string;
      follow_ups: string[];
      citations: SourceCitation[];
    }
  | { event: 'done'; conversation_id: string; message_id: string }
  | { event: 'error'; message: string };

export interface HealthInfo {
  status: string;
  service: string;
  gemini_configured: boolean;
  gemini_model: string;
  reliefweb_v2_configured: boolean;
}

export interface ConversationSummary {
  id: string;
  title: string;
  created_at: number;
  updated_at: number;
}

export interface StoredMessage {
  id: string;
  conversation_id: string;
  role: 'user' | 'assistant';
  content: string;
  visuals: VisualBlock[];
  tools_used: string[];
  created_at: number;
}

export interface PinnedVisualRecord {
  id: string;
  title: string;
  visual: VisualBlock;
  created_at: number;
}

export interface ChatTurnUI {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  visuals: VisualBlock[];
  toolsUsed: string[];
  followUps?: string[];
  citations?: SourceCitation[];
  error?: string;
}

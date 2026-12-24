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

export type VisualBlock =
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
      title: string;
      subtitle?: string;
      chart_type: 'line' | 'bar' | 'horizontal_bar' | 'stacked_bar' | 'area' | 'pie';
      categories: string[];
      series: ChartSeries[];
      unit: 'people' | 'usd' | 'percent' | 'claims';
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

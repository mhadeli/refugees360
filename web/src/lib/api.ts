import type {
  ChatStreamEvent,
  ConversationSummary,
  HealthInfo,
  PinnedVisualRecord,
  StoredMessage,
  VisualBlock,
} from '../types';

export async function fetchHealth(): Promise<HealthInfo> {
  const res = await fetch('/api/health');
  if (!res.ok) throw new Error('Failed to reach Refugee360 backend');
  return res.json();
}

export async function fetchGlobalOverview(): Promise<{ title: string; visuals: VisualBlock[] }> {
  const res = await fetch('/api/overview');
  if (!res.ok) throw new Error('Failed to load global overview');
  return res.json();
}

export interface TimelineYearPoint {
  year: number;
  refugees: number;
  asylum_seekers: number;
  oip: number;
  total: number;
}

export async function fetchCorridorsTimeline(): Promise<{
  latest_year: number;
  years: TimelineYearPoint[];
}> {
  const res = await fetch('/api/corridors/timeline');
  if (!res.ok) throw new Error('Failed to load corridor timeline');
  return res.json();
}

export async function fetchCorridorsByYear(
  year: number,
  opts?: { coo?: string; coa?: string; limit?: number },
): Promise<{
  year: number;
  total_displaced: number;
  flows: import('../types').FlowArc[];
}> {
  const params = new URLSearchParams({ year: String(year), limit: String(opts?.limit ?? 80) });
  if (opts?.coo) params.set('coo', opts.coo);
  if (opts?.coa) params.set('coa', opts.coa);
  const res = await fetch(`/api/corridors?${params.toString()}`);
  if (!res.ok) throw new Error(`Failed to load corridors for ${year}`);
  return res.json();
}

export async function fetchConversations(): Promise<ConversationSummary[]> {
  const res = await fetch('/api/conversations');
  if (!res.ok) return [];
  return res.json();
}

export async function fetchConversationMessages(id: string): Promise<StoredMessage[]> {
  const res = await fetch(`/api/conversations/${encodeURIComponent(id)}`);
  if (!res.ok) return [];
  return res.json();
}

export async function deleteConversation(id: string): Promise<void> {
  await fetch(`/api/conversations/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export async function fetchPinned(): Promise<PinnedVisualRecord[]> {
  const res = await fetch('/api/pinned');
  if (!res.ok) return [];
  return res.json();
}

export async function pinVisual(title: string, visual: VisualBlock): Promise<PinnedVisualRecord> {
  const res = await fetch('/api/pinned', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ title, visual }),
  });
  if (!res.ok) throw new Error('Failed to pin visual');
  return res.json();
}

export async function deletePinned(id: string): Promise<void> {
  await fetch(`/api/pinned/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export async function streamChat(
  conversationId: string | null,
  message: string,
  onEvent: (ev: ChatStreamEvent) => void,
): Promise<void> {
  const res = await fetch('/api/chat', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ conversation_id: conversationId, message }),
  });

  if (!res.ok || !res.body) {
    const errText = await res.text().catch(() => 'Chat request failed');
    onEvent({ event: 'error', message: errText });
    return;
  }

  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let buffer = '';

  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    buffer += decoder.decode(value, { stream: true });

    const chunks = buffer.split('\n\n');
    buffer = chunks.pop() ?? '';

    for (const chunk of chunks) {
      const lines = chunk.split('\n');
      for (const line of lines) {
        if (line.startsWith('data:')) {
          const jsonStr = line.slice(5).trim();
          if (!jsonStr) continue;
          try {
            const parsed = JSON.parse(jsonStr) as ChatStreamEvent;
            onEvent(parsed);
          } catch {
            // ignore keepalive or partial line
          }
        }
      }
    }
  }
}

export function formatNumber(val: number): string {
  return new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 }).format(val);
}

export function formatCompact(val: number, unit: string): string {
  const prefix = unit === 'usd' ? '$' : '';
  const suffix = unit === 'percent' ? '%' : '';
  if (unit === 'percent') return `${val.toFixed(1)}%`;
  const abs = Math.abs(val);
  if (abs >= 1_000_000_000) return `${prefix}${(val / 1_000_000_000).toFixed(2)}B${suffix}`;
  if (abs >= 1_000_000) return `${prefix}${(val / 1_000_000).toFixed(2)}M${suffix}`;
  if (abs >= 1_000) return `${prefix}${(val / 1_000).toFixed(1)}K${suffix}`;
  return `${prefix}${formatNumber(val)}${suffix}`;
}

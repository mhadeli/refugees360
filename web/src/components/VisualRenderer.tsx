import { useMemo } from 'react';
import type * as echarts from 'echarts';
import {
  Building2,
  ExternalLink,
  Newspaper,
  Pin,
  PinOff,
  ShieldCheck,
} from 'lucide-react';

import type { SourceCitation, VisualBlock } from '../types';
import { formatCompact } from '../lib/api';
import { EChartBox } from './EChartBox';
import { FlowMapCard } from './FlowMapCard';
import { DataTableCard } from './DataTableCard';

interface VisualRendererProps {
  block: VisualBlock;
  onPin?: (title: string, block: VisualBlock) => void;
  onUnpin?: () => void;
  isPinnedView?: boolean;
}

const TONE_CLASSES: Record<string, string> = {
  sky: 'border-sky-500/30 bg-sky-500/10 text-sky-300',
  amber: 'border-amber-500/30 bg-amber-500/10 text-amber-300',
  emerald: 'border-emerald-500/30 bg-emerald-500/10 text-emerald-300',
  rose: 'border-rose-500/30 bg-rose-500/10 text-rose-300',
  neutral: 'border-slate-700 bg-slate-800/60 text-slate-200',
};

function CardFrame({
  title,
  subtitle,
  citation,
  onPin,
  onUnpin,
  isPinnedView,
  children,
}: {
  title: string;
  subtitle?: string;
  citation: SourceCitation;
  onPin?: () => void;
  onUnpin?: () => void;
  isPinnedView?: boolean;
  children: React.ReactNode;
}) {
  return (
    <section className="rounded-2xl border border-slate-800/90 bg-slate-900/70 p-4 shadow-lg shadow-black/20 backdrop-blur">
      <div className="mb-3 flex items-start justify-between gap-3">
        <div>
          <h3 className="text-sm font-semibold tracking-tight text-slate-100">{title}</h3>
          {subtitle && <p className="mt-0.5 text-xs text-slate-400">{subtitle}</p>}
        </div>
        <div className="flex shrink-0 items-center gap-2">
          <a
            href={citation.url}
            target="_blank"
            rel="noreferrer"
            title={`${citation.source} — ${citation.dataset}`}
            className="inline-flex items-center gap-1 rounded-full border border-slate-700/80 bg-slate-950/70 px-2.5 py-1 text-[10px] font-medium text-slate-300 transition hover:border-sky-500/60 hover:text-sky-300"
          >
            <ShieldCheck className="h-3 w-3 text-emerald-400" />
            {citation.source} · {citation.period}
          </a>
          {isPinnedView && onUnpin ? (
            <button
              onClick={onUnpin}
              title="Remove from Pinned Board"
              className="rounded-lg border border-slate-700/80 bg-slate-950/60 p-1.5 text-slate-400 transition hover:border-rose-500/60 hover:text-rose-300"
            >
              <PinOff className="h-3.5 w-3.5" />
            </button>
          ) : (
            onPin && (
              <button
                onClick={onPin}
                title="Pin to Briefing Board"
                className="rounded-lg border border-slate-700/80 bg-slate-950/60 p-1.5 text-slate-400 transition hover:border-sky-500/60 hover:text-sky-300"
              >
                <Pin className="h-3.5 w-3.5" />
              </button>
            )
          )}
        </div>
      </div>
      {children}
    </section>
  );
}

function StandardChart({
  block,
}: {
  block: Extract<VisualBlock, { type: 'chart' }>;
}) {
  const option = useMemo<echarts.EChartsCoreOption>(() => {
    const horizontal = block.chart_type === 'horizontal_bar';
    const isArea = block.chart_type === 'area';
    const isLine = block.chart_type === 'line' || isArea;
    const isPie = block.chart_type === 'pie';

    if (isPie) {
      const first = block.series[0];
      return {
        backgroundColor: 'transparent',
        tooltip: {
          trigger: 'item',
          backgroundColor: '#0f172a',
          borderColor: '#334155',
          textStyle: { color: '#f8fafc', fontSize: 12 },
        },
        legend: { bottom: 0, textStyle: { color: '#94a3b8', fontSize: 11 } },
        series: [
          {
            type: 'pie',
            radius: ['42%', '70%'],
            label: { color: '#cbd5e1', fontSize: 11 },
            data: block.categories.map((name, idx) => ({
              name,
              value: first?.data[idx] ?? 0,
            })),
          },
        ],
      };
    }

    const categories = horizontal ? [...block.categories].reverse() : block.categories;

    return {
      backgroundColor: 'transparent',
      tooltip: {
        trigger: 'axis',
        axisPointer: { type: isLine ? 'line' : 'shadow' },
        backgroundColor: '#0f172a',
        borderColor: '#334155',
        textStyle: { color: '#f8fafc', fontSize: 12 },
        valueFormatter: (v: unknown) => formatCompact(Number(v ?? 0), block.unit),
      },
      legend: {
        top: 0,
        textStyle: { color: '#94a3b8', fontSize: 11 },
      },
      grid: {
        top: 36,
        left: horizontal ? 150 : 56,
        right: 20,
        bottom: 28,
      },
      xAxis: horizontal
        ? {
            type: 'value',
            axisLabel: {
              color: '#94a3b8',
              fontSize: 11,
              formatter: (v: number) => formatCompact(v, block.unit),
            },
            splitLine: { lineStyle: { color: '#1e293b' } },
          }
        : {
            type: 'category',
            data: categories,
            axisLabel: { color: '#94a3b8', fontSize: 11 },
            axisLine: { lineStyle: { color: '#334155' } },
          },
      yAxis: horizontal
        ? {
            type: 'category',
            data: categories,
            axisLabel: { color: '#cbd5e1', fontSize: 11, width: 140, overflow: 'truncate' },
            axisLine: { lineStyle: { color: '#334155' } },
          }
        : {
            type: 'value',
            axisLabel: {
              color: '#94a3b8',
              fontSize: 11,
              formatter: (v: number) => formatCompact(v, block.unit),
            },
            splitLine: { lineStyle: { color: '#1e293b' } },
          },
      series: block.series.map((s) => ({
        name: s.name,
        type: isLine ? 'line' : 'bar',
        smooth: isLine,
        stack: s.stack,
        areaStyle: isArea ? { opacity: 0.28 } : undefined,
        itemStyle: s.color ? { color: s.color, borderRadius: horizontal ? [0, 3, 3, 0] : [3, 3, 0, 0] } : undefined,
        data: horizontal ? [...s.data].reverse() : s.data,
      })),
    };
  }, [block]);

  const dynamicHeight =
    block.chart_type === 'horizontal_bar'
      ? Math.max(290, block.categories.length * 30 + 60)
      : 320;

  return <EChartBox option={option} height={dynamicHeight} />;
}

function SankeyChart({
  block,
}: {
  block: Extract<VisualBlock, { type: 'sankey' }>;
}) {
  const option = useMemo<echarts.EChartsCoreOption>(
    () => ({
      backgroundColor: 'transparent',
      tooltip: {
        trigger: 'item',
        backgroundColor: '#0f172a',
        borderColor: '#334155',
        textStyle: { color: '#f8fafc', fontSize: 12 },
        formatter: (params: Record<string, unknown>) => {
          const d = params.data as { source?: string; target?: string; value?: number; name?: string };
          if (d?.source && d?.target) {
            return `<div style="font-weight:600">${d.source} → ${d.target}</div>
                    <div style="color:#38bdf8">${formatCompact(d.value ?? 0, block.unit)}</div>`;
          }
          return `<div style="font-weight:600">${d?.name ?? ''}</div>`;
        },
      },
      series: [
        {
          type: 'sankey',
          layoutIterations: 32,
          emphasis: { focus: 'adjacency' },
          data: block.nodes,
          links: block.links,
          lineStyle: { color: 'gradient', curveness: 0.5, opacity: 0.45 },
          label: { color: '#e2e8f0', fontSize: 11 },
          itemStyle: { borderWidth: 0 },
        },
      ],
    }),
    [block],
  );

  return <EChartBox option={option} height={360} />;
}

export function VisualRenderer({
  block,
  onPin,
  onUnpin,
  isPinnedView,
}: VisualRendererProps) {
  const handlePin = onPin ? () => onPin(block.title, block) : undefined;

  switch (block.type) {
    case 'kpi_strip':
      return (
        <CardFrame
          title={block.title}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
        >
          <div className="grid grid-cols-2 gap-3 xl:grid-cols-4">
            {block.items.map((item, idx) => {
              const tone = TONE_CLASSES[item.tone ?? 'neutral'] ?? TONE_CLASSES.neutral;
              return (
                <div
                  key={idx}
                  className="rounded-xl border border-slate-800 bg-slate-950/60 p-3.5 transition hover:border-slate-700"
                >
                  <div className="text-[11px] font-medium uppercase tracking-wider text-slate-400">
                    {item.label}
                  </div>
                  <div className="mt-1.5 flex items-baseline gap-2">
                    <span className="text-2xl font-bold tracking-tight text-white tabular-nums">
                      {item.value}
                    </span>
                    {item.delta && (
                      <span className={`rounded-full border px-2 py-0.5 text-[10px] font-medium ${tone}`}>
                        {item.delta}
                      </span>
                    )}
                  </div>
                  {item.sublabel && (
                    <div className="mt-1 text-[11px] text-slate-400 truncate" title={item.sublabel}>
                      {item.sublabel}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </CardFrame>
      );

    case 'chart':
      return (
        <CardFrame
          title={block.title}
          subtitle={block.subtitle}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
        >
          <StandardChart block={block} />
        </CardFrame>
      );

    case 'sankey':
      return (
        <CardFrame
          title={block.title}
          subtitle={block.subtitle}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
        >
          <SankeyChart block={block} />
        </CardFrame>
      );

    case 'flow_map':
      return (
        <CardFrame
          title={block.title}
          subtitle={block.subtitle}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
        >
          <FlowMapCard flows={block.flows} period={block.citation.period} />
        </CardFrame>
      );

    case 'table':
      return (
        <CardFrame
          title={block.title}
          subtitle={block.subtitle}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
        >
          <DataTableCard title={block.title} columns={block.columns} rows={block.rows} />
        </CardFrame>
      );

    case 'entity_list':
      return (
        <CardFrame
          title={block.title}
          subtitle={block.subtitle}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
        >
          <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
            {block.entities.map((ent, idx) => (
              <div
                key={idx}
                className="flex flex-col justify-between rounded-xl border border-slate-800 bg-slate-950/60 p-3 transition hover:border-slate-700"
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="flex items-start gap-2">
                    <div className="mt-0.5 rounded-lg bg-slate-800/90 p-1.5 text-sky-400">
                      <Building2 className="h-3.5 w-3.5" />
                    </div>
                    <div>
                      <div className="text-xs font-semibold text-slate-100 leading-snug">
                        {ent.name}
                      </div>
                      <div className="text-[11px] text-slate-400">{ent.role}</div>
                    </div>
                  </div>
                  <div className="text-right">
                    <div className="font-mono text-sm font-bold text-emerald-400">
                      {ent.primary_metric}
                    </div>
                    {ent.secondary_metric && (
                      <div className="text-[10px] text-slate-500">{ent.secondary_metric}</div>
                    )}
                  </div>
                </div>
                <div className="mt-2.5 flex items-center justify-between gap-2">
                  <div className="flex flex-wrap gap-1">
                    {ent.tags.map((t, ti) => (
                      <span
                        key={ti}
                        className="rounded bg-slate-800/80 px-1.5 py-0.5 text-[10px] text-slate-300"
                      >
                        {t}
                      </span>
                    ))}
                  </div>
                  {ent.url && (
                    <a
                      href={ent.url}
                      target="_blank"
                      rel="noreferrer"
                      className="text-[10px] text-sky-400 hover:underline inline-flex items-center gap-0.5"
                    >
                      FTS <ExternalLink className="h-2.5 w-2.5" />
                    </a>
                  )}
                </div>
              </div>
            ))}
          </div>
        </CardFrame>
      );

    case 'context_feed':
      return (
        <CardFrame
          title={block.title}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
        >
          <div className="space-y-2.5">
            {block.items.map((item, idx) => (
              <a
                key={idx}
                href={item.url}
                target="_blank"
                rel="noreferrer"
                className="block rounded-xl border border-slate-800 bg-slate-950/60 p-3 transition hover:border-sky-500/50 hover:bg-slate-900"
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="flex items-start gap-2">
                    <Newspaper className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-400" />
                    <h4 className="text-xs font-semibold text-slate-100 leading-snug">
                      {item.title}
                    </h4>
                  </div>
                  <ExternalLink className="h-3.5 w-3.5 shrink-0 text-slate-500" />
                </div>
                {item.summary && (
                  <p className="mt-1.5 pl-5 text-[11px] leading-relaxed text-slate-400">
                    {item.summary}
                  </p>
                )}
                <div className="mt-2 flex items-center gap-3 pl-5 text-[10px] text-slate-500">
                  <span className="font-medium text-slate-300">{item.source}</span>
                  {item.published && <span>{item.published}</span>}
                </div>
              </a>
            ))}
            {block.items.length === 0 && (
              <p className="py-4 text-center text-xs text-slate-500">
                No recent field briefs matched this query.
              </p>
            )}
          </div>
        </CardFrame>
      );
  }
}

import { useMemo, useRef, useState } from 'react';
import type * as echarts from 'echarts';
import {
  ArrowRight,
  Building2,
  ExternalLink,
  ImageDown,
  Newspaper,
  Pin,
  PinOff,
  ShieldCheck,
  Table2,
} from 'lucide-react';

import type { SourceCitation, TableColumn, VisualBlock } from '../types';
import { formatCompact, formatNumber } from '../lib/api';
import { EChartBox, downloadChartPng } from './EChartBox';
import { FlowMapCard } from './FlowMapCard';
import { DataTableCard } from './DataTableCard';
import { ChoroplethMapView, PopulationPyramidView, TreemapView } from './RichVisuals';

interface VisualRendererProps {
  block: VisualBlock;
  theme?: 'dark' | 'light';
  onPin?: (title: string, block: VisualBlock) => void;
  onUnpin?: () => void;
  isPinnedView?: boolean;
}

const TONE_CLASSES: Record<string, string> = {
  sky: 'border-sky-500/30 bg-sky-500/10 text-sky-700 dark:text-sky-300',
  amber: 'border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-300',
  emerald: 'border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300',
  rose: 'border-red-500/35 bg-red-500/10 text-red-700 dark:text-red-300',
  neutral:
    'border-slate-300 bg-slate-100 text-slate-700 dark:border-slate-700 dark:bg-slate-800/60 dark:text-slate-200',
};

function CardFrame({
  actLabel,
  title,
  subtitle,
  citation,
  onPin,
  onUnpin,
  isPinnedView,
  headerActions,
  children,
}: {
  actLabel?: string;
  title: string;
  subtitle?: string;
  citation: SourceCitation;
  onPin?: () => void;
  onUnpin?: () => void;
  isPinnedView?: boolean;
  headerActions?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <section className="rounded-2xl border border-slate-200/90 bg-white p-5 shadow-xs transition dark:border-slate-800/90 dark:bg-slate-900/75 dark:shadow-lg dark:shadow-black/20">
      <div className="mb-4 flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          {actLabel && (
            <div className="mb-1 text-[10px] font-bold uppercase tracking-[0.16em] text-red-600 dark:text-red-400">
              {actLabel}
            </div>
          )}
          <h3 className="text-base font-bold leading-snug tracking-tight text-slate-900 dark:text-white">
            {title}
          </h3>
          {subtitle && (
            <p className="mt-1 text-xs leading-relaxed text-slate-500 dark:text-slate-400">
              {subtitle}
            </p>
          )}
        </div>
        <div className="flex shrink-0 items-center gap-2">
          {headerActions}
          <a
            href={citation.url}
            target="_blank"
            rel="noreferrer"
            title={`${citation.source} — ${citation.dataset}`}
            className="inline-flex items-center gap-1 rounded-full border border-slate-200 bg-slate-50 px-2.5 py-1 text-[10px] font-medium text-slate-600 transition hover:border-slate-400 hover:text-slate-900 dark:border-slate-700/80 dark:bg-slate-950/70 dark:text-slate-300 dark:hover:text-white"
          >
            <ShieldCheck className="h-3 w-3 text-emerald-500 dark:text-emerald-400" />
            {citation.source} · {citation.period}
          </a>
          {isPinnedView && onUnpin ? (
            <button
              onClick={onUnpin}
              title="Remove from Pinned Board"
              className="rounded-lg border border-slate-200 bg-slate-50 p-1.5 text-slate-500 transition hover:border-red-500/60 hover:text-red-600 dark:border-slate-700/80 dark:bg-slate-950/60 dark:text-slate-400 dark:hover:text-red-300"
            >
              <PinOff className="h-3.5 w-3.5" />
            </button>
          ) : (
            onPin && (
              <button
                onClick={onPin}
                title="Pin to Briefing Board"
                className="rounded-lg border border-slate-200 bg-slate-50 p-1.5 text-slate-500 transition hover:border-sky-500/60 hover:text-sky-600 dark:border-slate-700/80 dark:bg-slate-950/60 dark:text-slate-400 dark:hover:text-sky-300"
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

/** Opening 5-Second Editorial Hero Briefing */
function HeroBriefingCard({
  block,
}: {
  block: Extract<VisualBlock, { type: 'hero_briefing' }>;
}) {
  return (
    <section className="relative overflow-hidden rounded-2xl border border-slate-200 bg-white p-6 shadow-sm dark:border-slate-800 dark:bg-slate-900/90 dark:shadow-2xl">
      {/* Subtle vermilion editorial top accent rule */}
      <div className="absolute inset-x-0 top-0 h-1 bg-gradient-to-r from-red-600 via-red-500 to-slate-400 dark:to-slate-700" />

      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-[10px] font-bold uppercase tracking-[0.18em] text-red-600 dark:text-red-400">
          {block.kicker}
        </span>
        <a
          href={block.citation.url}
          target="_blank"
          rel="noreferrer"
          className="inline-flex items-center gap-1 rounded-full border border-slate-200 bg-slate-50 px-2.5 py-0.5 text-[10px] font-medium text-slate-600 hover:border-slate-400 dark:border-slate-700 dark:bg-slate-950 dark:text-slate-300"
        >
          <ShieldCheck className="h-3 w-3 text-emerald-500" />
          {block.citation.source}
        </a>
      </div>

      {/* Main Finding — readable within 5 seconds */}
      <h1 className="mt-2.5 max-w-4xl text-2xl font-extrabold leading-tight tracking-tight text-slate-950 sm:text-[28px] dark:text-white">
        {block.headline}
      </h1>
      <p className="mt-2 max-w-3xl text-xs leading-relaxed text-slate-600 sm:text-sm dark:text-slate-300">
        {block.subheadline}
      </p>

      {/* Primary Hero Metric + 3 Supporting Callouts */}
      <div className="mt-5 grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <div className="rounded-xl border border-red-500/30 bg-red-50/70 p-4 dark:border-red-500/30 dark:bg-red-950/25">
          <div className="text-[10px] font-bold uppercase tracking-wider text-red-700 dark:text-red-400">
            {block.primary_label}
          </div>
          <div className="mt-1 font-mono text-4xl font-extrabold tracking-tight text-slate-950 tabular-nums dark:text-white">
            {block.primary_stat}
          </div>
          <div className="mt-1 text-[11px] text-slate-600 dark:text-slate-400">
            Complete global forced displacement
          </div>
        </div>

        {block.supporting_stats.map((st, i) => {
          const tone = TONE_CLASSES[st.tone ?? 'neutral'] ?? TONE_CLASSES.neutral;
          return (
            <div
              key={i}
              className="rounded-xl border border-slate-200 bg-slate-50/80 p-4 dark:border-slate-800 dark:bg-slate-950/60"
            >
              <div className="text-[10px] font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                {st.label}
              </div>
              <div className="mt-1.5 flex items-baseline gap-2">
                <span className="font-mono text-2xl font-bold tracking-tight text-slate-900 tabular-nums dark:text-white">
                  {st.value}
                </span>
                {st.delta && (
                  <span
                    className={`rounded-full border px-2 py-0.5 text-[10px] font-semibold ${tone}`}
                  >
                    {st.delta}
                  </span>
                )}
              </div>
              {st.sublabel && (
                <div className="mt-1 text-[11px] text-slate-500 dark:text-slate-400">
                  {st.sublabel}
                </div>
              )}
            </div>
          );
        })}
      </div>

      {/* 4 Decision-Grade Insights (Finding + Evidence + Action) */}
      {block.insights.length > 0 && (
        <div className="mt-5 border-t border-slate-200 pt-4 dark:border-slate-800">
          <div className="mb-3 text-[10px] font-bold uppercase tracking-[0.15em] text-slate-500 dark:text-slate-400">
            Key Strategic Findings &amp; Recommended Actions
          </div>
          <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
            {block.insights.map((ins, idx) => (
              <div
                key={idx}
                className="flex flex-col justify-between rounded-xl border border-slate-200/90 bg-slate-50/60 p-3.5 dark:border-slate-800 dark:bg-slate-950/50"
              >
                <div>
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[10px] font-bold uppercase tracking-wider text-red-600 dark:text-red-400">
                      0{idx + 1} · {ins.tag}
                    </span>
                    <span className="text-[10px] text-slate-400 dark:text-slate-500">
                      {ins.confidence}
                    </span>
                  </div>
                  <p className="mt-1 text-xs font-semibold leading-snug text-slate-900 dark:text-slate-100">
                    {ins.headline}
                  </p>
                  <p className="mt-1 text-[11px] leading-relaxed text-slate-600 dark:text-slate-400">
                    {ins.evidence}
                  </p>
                </div>
                <div className="mt-2.5 flex items-start gap-1.5 border-t border-slate-200/80 pt-2 text-[11px] font-medium text-slate-800 dark:border-slate-800/80 dark:text-slate-200">
                  <ArrowRight className="mt-0.5 h-3 w-3 shrink-0 text-red-600 dark:text-red-400" />
                  <span>{ins.action}</span>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}
    </section>
  );
}

/** Editorial Standard Chart with Direct Labels, Crisis Annotations & Inline CSV Table */
function StandardChart({
  block,
  theme,
  showTable,
  onChartReady,
}: {
  block: Extract<VisualBlock, { type: 'chart' }>;
  theme: 'dark' | 'light';
  showTable: boolean;
  onChartReady?: (chart: echarts.ECharts | null) => void;
}) {
  const isDark = theme === 'dark';
  const [viewOverride, setViewOverride] = useState<'default' | 'alt'>('default');

  const canToggleLineArea = block.chart_type === 'line' || block.chart_type === 'area';
  const canToggleBarTreemap = block.chart_type === 'horizontal_bar';

  const effectiveType =
    canToggleLineArea && viewOverride === 'alt'
      ? block.chart_type === 'line'
        ? 'area'
        : 'line'
      : canToggleBarTreemap && viewOverride === 'alt'
        ? 'treemap'
        : block.chart_type;

  const option = useMemo<echarts.EChartsCoreOption>(() => {
    const horizontal = effectiveType === 'horizontal_bar';
    const isArea = effectiveType === 'area';
    const isLine = effectiveType === 'line' || isArea;
    const isPie = effectiveType === 'pie';
    const isTreemap = effectiveType === 'treemap';
    const useDirect = Boolean(block.direct_labels);

    const tooltipBg = isDark ? 'rgba(15, 23, 42, 0.96)' : 'rgba(255, 255, 255, 0.98)';
    const tooltipBorder = isDark ? '#334155' : '#cbd5e1';
    const tooltipText = isDark ? '#f8fafc' : '#0f172a';
    const axisMuted = isDark ? '#94a3b8' : '#475569';
    const axisLabel = isDark ? '#e2e8f0' : '#1e293b';
    const axisLine = isDark ? '#334155' : '#cbd5e1';
    const splitLine = isDark ? 'rgba(148, 163, 184, 0.10)' : 'rgba(15, 23, 42, 0.08)';

    if (isTreemap) {
      const palette = isDark
        ? ['#dc2626', '#b91c1c', '#0284c7', '#0369a1', '#334155', '#475569', '#1e293b']
        : ['#dc2626', '#ef4444', '#0284c7', '#0ea5e9', '#475569', '#64748b', '#94a3b8'];
      const items = block.categories.map((cat, idx) => ({
        name: cat,
        value: block.series.reduce((sum, s) => sum + (s.data[idx] ?? 0), 0),
      }));
      const total = Math.max(
        items.reduce((s, i) => s + i.value, 0),
        1,
      );
      return {
        backgroundColor: 'transparent',
        tooltip: {
          backgroundColor: tooltipBg,
          borderColor: tooltipBorder,
          textStyle: { color: tooltipText, fontSize: 12 },
          formatter: (p: { name: string; value: number }) =>
            `<b>${p.name}</b><br/>${formatCompact(p.value ?? 0, block.unit)} (${(((p.value ?? 0) / total) * 100).toFixed(1)}%)`,
        },
        series: [
          {
            type: 'treemap',
            roam: false,
            nodeClick: false,
            breadcrumb: { show: false },
            width: '100%',
            height: '100%',
            itemStyle: {
              borderColor: isDark ? '#0f172a' : '#ffffff',
              borderWidth: 2,
              gapWidth: 2,
              borderRadius: 4,
            },
            label: {
              show: true,
              color: '#ffffff',
              fontSize: 11.5,
              fontWeight: 600,
              formatter: (p: { name: string; value: number }) =>
                `${p.name}\n${formatCompact(p.value, block.unit)}`,
            },
            data: items.map((it, idx) => ({
              ...it,
              itemStyle: { color: palette[Math.min(idx, palette.length - 1)] },
            })),
          },
        ],
      };
    }

    if (isPie) {
      const first = block.series[0];
      return {
        backgroundColor: 'transparent',
        tooltip: {
          trigger: 'item',
          backgroundColor: tooltipBg,
          borderColor: tooltipBorder,
          textStyle: { color: tooltipText, fontSize: 12 },
        },
        legend: { bottom: 0, textStyle: { color: axisMuted, fontSize: 11 } },
        series: [
          {
            type: 'pie',
            radius: ['42%', '70%'],
            label: { color: axisLabel, fontSize: 11 },
            data: block.categories.map((name, idx) => ({
              name,
              value: first?.data[idx] ?? 0,
            })),
          },
        ],
      };
    }

    const categories = horizontal ? [...block.categories].reverse() : block.categories;

    // For stacked horizontal bars with direct_labels, compute row totals so the last series prints the clean total
    const rowTotals = horizontal
      ? categories.map((_, revIdx) => {
          const origIdx = block.categories.length - 1 - revIdx;
          return block.series.reduce((acc, s) => acc + (s.data[origIdx] ?? 0), 0);
        })
      : [];

    const hasEndLabels = isLine && useDirect && !isArea;
    const annotations = block.annotations ?? [];

    return {
      backgroundColor: 'transparent',
      tooltip: {
        trigger: 'axis',
        axisPointer: { type: isLine ? 'line' : 'shadow' },
        backgroundColor: tooltipBg,
        borderColor: tooltipBorder,
        textStyle: { color: tooltipText, fontSize: 12 },
        valueFormatter: (v: unknown) => formatCompact(Number(v ?? 0), block.unit),
      },
      legend: {
        show: !hasEndLabels && block.series.length > 1,
        top: 0,
        left: 0,
        icon: 'roundRect',
        itemWidth: 10,
        itemHeight: 10,
        textStyle: { color: axisMuted, fontSize: 11 },
      },
      grid: {
        top: hasEndLabels ? 52 : block.series.length > 1 ? 36 : 18,
        left: horizontal ? 128 : 54,
        right: hasEndLabels ? 164 : horizontal && useDirect ? 68 : 20,
        bottom: 26,
      },
      xAxis: horizontal
        ? {
            type: 'value',
            axisLabel: {
              color: axisMuted,
              fontSize: 11,
              formatter: (v: number) => formatCompact(v, block.unit),
            },
            splitLine: { lineStyle: { color: splitLine } },
            axisLine: { show: false },
          }
        : {
            type: 'category',
            boundaryGap: !isLine,
            data: categories,
            axisLabel: { color: axisMuted, fontSize: 11 },
            axisLine: { lineStyle: { color: axisLine } },
            axisTick: { show: false },
          },
      yAxis: horizontal
        ? {
            type: 'category',
            data: categories,
            axisLabel: { color: axisLabel, fontSize: 11.5, fontWeight: 500, width: 120, overflow: 'truncate' },
            axisLine: { show: false },
            axisTick: { show: false },
          }
        : {
            type: 'value',
            axisLabel: {
              color: axisMuted,
              fontSize: 11,
              formatter: (v: number) => formatCompact(v, block.unit),
            },
            splitLine: { lineStyle: { color: splitLine } },
            axisLine: { show: false },
          },
      series: block.series.map((s, sIdx) => {
        const isLastSeries = sIdx === block.series.length - 1;
        const dataVals = horizontal ? [...s.data].reverse() : s.data;
        const isPrimaryLine = isLine && sIdx === 0;

        return {
          name: s.name,
          type: isLine ? 'line' : 'bar',
          smooth: isLine ? 0.18 : false,
          showSymbol: isLine ? false : undefined,
          symbolSize: 6,
          barMaxWidth: 22,
          stack: s.stack,
          lineStyle: isLine ? { width: isPrimaryLine ? 3 : 2 } : undefined,
          areaStyle: isArea ? { opacity: isDark ? 0.22 : 0.16 } : undefined,
          itemStyle: s.color
            ? {
                color: s.color,
                borderRadius: horizontal
                  ? isLastSeries || !s.stack
                    ? [0, 4, 4, 0]
                    : 0
                  : [3, 3, 0, 0],
              }
            : undefined,
          endLabel: hasEndLabels
            ? {
                show: true,
                distance: 8,
                color: s.color ?? axisLabel,
                fontSize: 11,
                fontWeight: isPrimaryLine ? 700 : 500,
                formatter: (p: { seriesName: string; value: number }) => {
                  const shortSeries = p.seriesName
                    .replace('Internally Displaced (IDPs)', 'IDPs')
                    .replace('Refugees (UNHCR)', 'Refugees')
                    .replace('Other in Need (OIP)', 'OIP')
                    .replace(/\s*\(.*?\)/g, '');
                  return `${shortSeries} · ${formatCompact(p.value, block.unit)}`;
                },
              }
            : undefined,
          labelLayout: hasEndLabels ? { moveOverlap: 'shiftY' } : undefined,
          label:
            horizontal && useDirect && isLastSeries
              ? {
                  show: true,
                  position: 'right',
                  distance: 6,
                  color: axisLabel,
                  fontSize: 11,
                  fontWeight: 600,
                  fontFamily: 'monospace',
                  formatter: (p: { dataIndex: number }) =>
                    formatCompact(rowTotals[p.dataIndex] ?? 0, block.unit),
                }
              : undefined,
          markLine:
            sIdx === 0 && annotations.length > 0
              ? {
                  silent: true,
                  symbol: ['none', 'none'],
                  lineStyle: {
                    type: 'dashed',
                    color: isDark ? 'rgba(148,163,184,0.35)' : 'rgba(71,85,105,0.35)',
                    width: 1,
                  },
                  data: annotations.map((a, aIdx) => ({
                    xAxis: a.x,
                    label: {
                      show: true,
                      position: 'end',
                      distance: aIdx % 2 === 1 ? 22 : 4,
                      align: aIdx === annotations.length - 1 ? 'left' : 'right',
                      color: axisMuted,
                      fontSize: 10,
                      fontWeight: 600,
                      backgroundColor: isDark ? 'rgba(15,23,42,0.88)' : 'rgba(255,255,255,0.92)',
                      padding: [2, 5],
                      borderRadius: 4,
                      formatter: `${a.x} · ${a.label}`,
                    },
                  })),
                }
              : undefined,
          data: dataVals,
        };
      }),
    };
  }, [block, effectiveType, isDark]);

  const dynamicHeight =
    effectiveType === 'horizontal_bar'
      ? Math.max(290, block.categories.length * 32 + 52)
      : 350;

  if (showTable) {
    const cols: TableColumn[] = [
      { key: 'category', label: 'Category', align: 'left', format: 'text' },
      ...block.series.map((s) => ({
        key: s.name,
        label: s.name,
        align: 'right' as const,
        format: (block.unit === 'usd'
          ? 'currency'
          : block.unit === 'percent'
            ? 'percent'
            : 'number') as TableColumn['format'],
      })),
    ];
    const rows = block.categories.map((cat, idx) => {
      const row: Record<string, unknown> = { category: cat };
      for (const s of block.series) {
        row[s.name] = s.data[idx] ?? 0;
      }
      return row;
    });
    return <DataTableCard title={block.title} columns={cols} rows={rows} />;
  }

  return (
    <div>
      {(canToggleLineArea || canToggleBarTreemap) && (
        <div className="mb-2 flex justify-end">
          <div className="inline-flex rounded-lg border border-slate-200 bg-slate-50 p-0.5 text-[10.5px] dark:border-slate-700 dark:bg-slate-900">
            <button
              onClick={() => setViewOverride('default')}
              className={`rounded-md px-2 py-0.5 font-medium transition ${
                viewOverride === 'default'
                  ? 'bg-slate-900 text-white dark:bg-slate-700'
                  : 'text-slate-500 hover:text-slate-900 dark:text-slate-400 dark:hover:text-white'
              }`}
            >
              {canToggleBarTreemap ? 'Bars' : block.chart_type === 'line' ? 'Lines' : 'Area'}
            </button>
            <button
              onClick={() => setViewOverride('alt')}
              className={`rounded-md px-2 py-0.5 font-medium transition ${
                viewOverride === 'alt'
                  ? 'bg-slate-900 text-white dark:bg-slate-700'
                  : 'text-slate-500 hover:text-slate-900 dark:text-slate-400 dark:hover:text-white'
              }`}
            >
              {canToggleBarTreemap ? 'Treemap' : block.chart_type === 'line' ? 'Area' : 'Lines'}
            </button>
          </div>
        </div>
      )}
      <EChartBox option={option} height={dynamicHeight} onChartReady={onChartReady} />
    </div>
  );
}

/** ACT III: Host Capacity Paradox Quadrant Matrix (Log GDP/cap vs Displaced per 1,000 Residents) */
function ScatterMatrixChart({
  block,
  theme,
  showTable,
}: {
  block: Extract<VisualBlock, { type: 'scatter_matrix' }>;
  theme: 'dark' | 'light';
  showTable: boolean;
}) {
  const isDark = theme === 'dark';

  const option = useMemo<echarts.EChartsCoreOption>(() => {
    const maxSize = Math.max(...block.points.map((p) => p.size), 1);
    const maxY = Math.max(...block.points.map((p) => p.y), block.y_threshold * 1.5);
    const yCeil = Math.ceil((maxY * 1.2) / 20) * 20;
    const axisMuted = isDark ? '#94a3b8' : '#475569';
    const labelColor = isDark ? '#f1f5f9' : '#0f172a';
    const splitLine = isDark ? 'rgba(148,163,184,0.10)' : 'rgba(15,23,42,0.08)';
    const red = isDark ? '#ef4444' : '#dc2626';
    const slate = isDark ? '#94a3b8' : '#64748b';
    const blue = isDark ? '#38bdf8' : '#0284c7';

    const seriesData = block.points.map((p) => {
      const isStrain = p.group === 'strain';
      const isHighIncome = p.group === 'high_income';
      const color = isStrain ? red : isHighIncome ? blue : slate;
      const d = Math.max(12, Math.min(44, 10 + Math.sqrt(p.size / maxSize) * 34));
      return {
        name: p.name,
        iso3: p.iso3,
        metricNote: p.metric_note,
        group: p.group,
        value: [p.x, p.y, p.size],
        symbolSize: d,
        itemStyle: {
          color: isStrain
            ? isDark
              ? 'rgba(239, 68, 68, 0.25)'
              : 'rgba(220, 38, 38, 0.18)'
            : isHighIncome
              ? isDark
                ? 'rgba(56, 189, 248, 0.20)'
                : 'rgba(2, 132, 199, 0.14)'
              : isDark
                ? 'rgba(148, 163, 184, 0.18)'
                : 'rgba(100, 116, 139, 0.14)',
          borderColor: color,
          borderWidth: isStrain ? 2.2 : 1.5,
        },
        label: {
          show: true,
          position: p.y > maxY * 0.85 ? 'right' : 'top',
          distance: 5,
          formatter: p.name,
          color: isStrain ? (isDark ? '#fca5a5' : '#b91c1c') : labelColor,
          fontSize: isStrain ? 11 : 10,
          fontWeight: isStrain ? 700 : 500,
        },
      };
    });

    return {
      backgroundColor: 'transparent',
      tooltip: {
        trigger: 'item',
        backgroundColor: isDark ? 'rgba(15,23,42,0.96)' : 'rgba(255,255,255,0.98)',
        borderColor: isDark ? '#334155' : '#cbd5e1',
        textStyle: { color: isDark ? '#f8fafc' : '#0f172a', fontSize: 12 },
        formatter: (params: Record<string, unknown>) => {
          const d = params.data as {
            name: string;
            metricNote: string;
            value: [number, number, number];
          };
          return `<div style="font-weight:700;font-size:13px;margin-bottom:4px">${d.name}</div>
                  <div style="font-family:monospace;font-size:12px"><b>${d.value[1].toFixed(1)}</b> displaced per 1,000 residents</div>
                  <div style="font-family:monospace;font-size:12px">GDP / capita: <b>$${formatNumber(d.value[0])}</b></div>
                  <div style="color:${axisMuted};font-size:11px;margin-top:3px">${d.metricNote}</div>`;
        },
      },
      grid: { top: 36, left: 60, right: 28, bottom: 52 },
      xAxis: {
        type: block.x_log ? 'log' : 'value',
        name: block.x_label,
        nameLocation: 'middle',
        nameGap: 32,
        nameTextStyle: { color: axisMuted, fontSize: 11, fontWeight: 600 },
        min: 700,
        max: 120000,
        axisLabel: {
          color: axisMuted,
          fontSize: 10.5,
          formatter: (v: number) =>
            v >= 1000 ? `$${(v / 1000).toFixed(0)}K` : `$${v}`,
        },
        splitLine: { lineStyle: { color: splitLine } },
        axisLine: { lineStyle: { color: isDark ? '#334155' : '#cbd5e1' } },
      },
      yAxis: {
        type: 'value',
        name: block.y_label,
        nameLocation: 'middle',
        nameGap: 44,
        nameTextStyle: { color: axisMuted, fontSize: 11, fontWeight: 600 },
        min: 0,
        max: yCeil,
        axisLabel: { color: axisMuted, fontSize: 10.5 },
        splitLine: { lineStyle: { color: splitLine } },
        axisLine: { show: false },
      },
      series: [
        {
          type: 'scatter',
          data: seriesData,
          labelLayout: { hideOverlap: true, moveOverlap: 'shiftY' },
          markArea: {
            silent: true,
            itemStyle: {
              color: isDark ? 'rgba(239, 68, 68, 0.08)' : 'rgba(220, 38, 38, 0.055)',
              borderColor: isDark ? 'rgba(239, 68, 68, 0.25)' : 'rgba(220, 38, 38, 0.2)',
              borderWidth: 1,
              borderType: 'dashed',
            },
            label: {
              show: true,
              position: 'insideTopLeft',
              distance: 10,
              color: isDark ? '#fca5a5' : '#b91c1c',
              fontSize: 10,
              fontWeight: 700,
            },
            data: [
              [
                {
                  name: block.quadrant_callout,
                  xAxis: 700,
                  yAxis: block.y_threshold,
                },
                {
                  xAxis: block.x_threshold,
                  yAxis: yCeil,
                },
              ],
            ],
          },
        },
      ],
    };
  }, [block, isDark]);

  if (showTable) {
    const cols: TableColumn[] = [
      { key: 'name', label: 'Host Country', align: 'left', format: 'text' },
      { key: 'size', label: 'Displaced Hosted', align: 'right', format: 'number' },
      { key: 'y', label: 'Per 1,000 Residents', align: 'right', format: 'number' },
      { key: 'x', label: 'GDP / Capita', align: 'right', format: 'currency' },
      { key: 'metric_note', label: 'Economic Load', align: 'left', format: 'text' },
    ];
    return (
      <DataTableCard
        title={block.title}
        columns={cols}
        rows={block.points as unknown as Record<string, unknown>[]}
      />
    );
  }

  return (
    <div>
      <EChartBox option={option} height={400} />
      <div className="mt-2 flex flex-wrap items-center gap-4 text-[11px] text-slate-500 dark:text-slate-400">
        <span className="inline-flex items-center gap-1.5">
          <span className="h-2.5 w-2.5 rounded-full border-2 border-red-500 bg-red-500/20" />
          Extreme strain (GDP &lt; $10K, ≥25 per 1K)
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="h-2.5 w-2.5 rounded-full border-2 border-slate-400 bg-slate-400/20" />
          Middle / lower-income host
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="h-2.5 w-2.5 rounded-full border-2 border-sky-500 bg-sky-500/20" />
          High-income host (GDP ≥ $25K)
        </span>
        <span className="ml-auto text-slate-400">Bubble area ∝ total displaced hosted</span>
      </div>
    </div>
  );
}

/** ACT IV: Editorial Funding Gap Bullet Chart (Actual Funded % vs Unmet Shortfall USD) */
function FundingGapBarsView({
  block,
  showTable,
}: {
  block: Extract<VisualBlock, { type: 'funding_gap_bars' }>;
  showTable: boolean;
}) {
  const [sortBy, setSortBy] = useState<'gap' | 'coverage'>('gap');

  const sorted = useMemo(() => {
    const copy = [...block.items];
    if (sortBy === 'coverage') {
      copy.sort((a, b) => a.coverage_pct - b.coverage_pct);
    } else {
      copy.sort((a, b) => b.gap_usd - a.gap_usd);
    }
    return copy;
  }, [block.items, sortBy]);

  if (showTable) {
    const cols: TableColumn[] = [
      { key: 'name', label: 'Humanitarian Appeal', align: 'left', format: 'text' },
      { key: 'required_usd', label: 'Required (USD)', align: 'right', format: 'currency' },
      { key: 'funded_usd', label: 'Funded (USD)', align: 'right', format: 'currency' },
      { key: 'gap_usd', label: 'Unmet Gap (USD)', align: 'right', format: 'currency' },
      { key: 'coverage_pct', label: 'Coverage %', align: 'right', format: 'percent' },
    ];
    return (
      <DataTableCard
        title={block.title}
        columns={cols}
        rows={sorted as unknown as Record<string, unknown>[]}
      />
    );
  }

  return (
    <div>
      {/* Top Global Funding Bar + Sort Switch */}
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3 rounded-xl border border-slate-200 bg-slate-50 px-3.5 py-2.5 dark:border-slate-800 dark:bg-slate-950/60">
        <div className="flex flex-wrap items-center gap-4 text-xs">
          <div>
            <span className="text-slate-500 dark:text-slate-400">Funded: </span>
            <strong className="font-mono text-slate-900 dark:text-white">
              {formatCompact(block.total_funded_usd, 'usd')}
            </strong>
          </div>
          <div>
            <span className="text-slate-500 dark:text-slate-400">Unmet Gap: </span>
            <strong className="font-mono text-red-600 dark:text-red-400">
              {formatCompact(block.total_gap_usd, 'usd')}
            </strong>
          </div>
          <div>
            <span className="text-slate-500 dark:text-slate-400">Global Avg: </span>
            <strong className="font-mono text-slate-900 dark:text-white">
              {block.global_coverage_pct.toFixed(1)}%
            </strong>
          </div>
        </div>

        <div className="inline-flex rounded-lg border border-slate-200 bg-white p-0.5 text-[11px] dark:border-slate-700 dark:bg-slate-900">
          <button
            onClick={() => setSortBy('gap')}
            className={`rounded-md px-2.5 py-1 font-medium transition ${
              sortBy === 'gap'
                ? 'bg-slate-900 text-white dark:bg-slate-700'
                : 'text-slate-500 hover:text-slate-900 dark:text-slate-400 dark:hover:text-white'
            }`}
          >
            Largest $ Gap
          </button>
          <button
            onClick={() => setSortBy('coverage')}
            className={`rounded-md px-2.5 py-1 font-medium transition ${
              sortBy === 'coverage'
                ? 'bg-red-600 text-white'
                : 'text-slate-500 hover:text-slate-900 dark:text-slate-400 dark:hover:text-white'
            }`}
          >
            Most Neglected (%)
          </button>
        </div>
      </div>

      {/* Bullet / Coverage Rows with Benchmark Line */}
      <div className="relative space-y-2.5">
        {sorted.map((item) => {
          const pct = Math.max(0, Math.min(100, item.coverage_pct));
          const isCritical = item.coverage_pct < 40;
          return (
            <div key={item.name} className="grid grid-cols-12 items-center gap-3 text-xs">
              {/* Appeal Name */}
              <div className="col-span-4 sm:col-span-3 truncate" title={item.name}>
                <span
                  className={`font-medium ${
                    isCritical
                      ? 'text-slate-950 dark:text-white'
                      : 'text-slate-700 dark:text-slate-300'
                  }`}
                >
                  {item.short_name}
                </span>
              </div>

              {/* Coverage Bar with Global Benchmark Marker */}
              <div className="col-span-5 sm:col-span-6 relative h-5 flex items-center">
                <div className="h-3.5 w-full overflow-hidden rounded-sm bg-slate-200/80 dark:bg-slate-800/90">
                  <div
                    className={`h-full rounded-sm transition-all duration-300 ${
                      isCritical ? 'bg-red-600 dark:bg-red-500' : 'bg-sky-600 dark:bg-sky-500'
                    }`}
                    style={{ width: `${Math.max(2, pct)}%` }}
                  />
                </div>
                {/* Vertical Global Coverage Average Line */}
                <div
                  title={`Global average: ${block.global_coverage_pct.toFixed(1)}%`}
                  className="pointer-events-none absolute top-0 bottom-0 border-l-[1.5px] border-dashed border-slate-700/75 dark:border-slate-300/65"
                  style={{ left: `${Math.min(100, block.global_coverage_pct)}%` }}
                />
              </div>

              {/* Direct Data Label: % Funded + $ Unmet Gap */}
              <div className="col-span-3 flex items-baseline justify-end gap-2 whitespace-nowrap font-mono tabular-nums">
                <span
                  className={`text-xs font-bold ${
                    isCritical
                      ? 'text-red-600 dark:text-red-400'
                      : 'text-slate-800 dark:text-slate-200'
                  }`}
                >
                  {item.coverage_pct.toFixed(1)}%
                </span>
                <span className="hidden sm:inline text-[11px] text-slate-500 dark:text-slate-400">
                  {formatCompact(item.gap_usd, 'usd')} gap
                </span>
              </div>
            </div>
          );
        })}
      </div>

      {/* Clean Minimal Scale Footnote */}
      <div className="mt-4 flex flex-wrap items-center gap-4 border-t border-slate-200 pt-2.5 text-[11px] text-slate-500 dark:border-slate-800 dark:text-slate-400">
        <span className="inline-flex items-center gap-1.5">
          <span className="h-2.5 w-2.5 rounded-xs bg-red-600 dark:bg-red-500" />
          Critically underfunded (&lt;40%)
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="h-2.5 w-2.5 rounded-xs bg-sky-600 dark:bg-sky-500" />
          ≥40% funded
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="h-3 border-l-[1.5px] border-dashed border-slate-600 dark:border-slate-300" />
          Global average ({block.global_coverage_pct.toFixed(1)}%)
        </span>
      </div>
    </div>
  );
}

function SankeyChart({
  block,
  theme,
}: {
  block: Extract<VisualBlock, { type: 'sankey' }>;
  theme: 'dark' | 'light';
}) {
  const isDark = theme === 'dark';

  const option = useMemo<echarts.EChartsCoreOption>(
    () => ({
      backgroundColor: 'transparent',
      tooltip: {
        trigger: 'item',
        backgroundColor: isDark ? '#0f172a' : '#ffffff',
        borderColor: isDark ? '#334155' : '#cbd5e1',
        textStyle: { color: isDark ? '#f8fafc' : '#0f172a', fontSize: 12 },
        formatter: (params: Record<string, unknown>) => {
          const d = params.data as {
            source?: string;
            target?: string;
            value?: number;
            name?: string;
          };
          if (d?.source && d?.target) {
            return `<div style="font-weight:600">${d.source} → ${d.target}</div>
                    <div style="color:${isDark ? '#38bdf8' : '#0284c7'}">${formatCompact(d.value ?? 0, block.unit)}</div>`;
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
          lineStyle: { color: 'gradient', curveness: 0.5, opacity: isDark ? 0.45 : 0.55 },
          label: { color: isDark ? '#e2e8f0' : '#1e293b', fontSize: 11 },
          itemStyle: { borderWidth: 0 },
        },
      ],
    }),
    [block, isDark],
  );

  return <EChartBox option={option} height={360} />;
}

export function VisualRenderer({
  block,
  theme = 'dark',
  onPin,
  onUnpin,
  isPinnedView,
}: VisualRendererProps) {
  const [showTable, setShowTable] = useState(false);
  const chartInstRef = useRef<echarts.ECharts | null>(null);
  const isDark = theme === 'dark';

  const pngBtn = !showTable ? (
    <button
      onClick={() => downloadChartPng(chartInstRef.current, 'title' in block ? block.title : 'chart', isDark)}
      title="Download 2× PNG image"
      className="inline-flex items-center gap-1 rounded-full border border-slate-200 bg-slate-50 px-2 py-1 text-[10px] font-medium text-slate-600 transition hover:border-sky-500/60 hover:text-sky-600 dark:border-slate-700 dark:bg-slate-950/70 dark:text-slate-300 dark:hover:text-sky-300"
    >
      <ImageDown className="h-3 w-3" />
      PNG
    </button>
  ) : null;

  const tableToggleBtn = (
    <button
      onClick={() => setShowTable((v) => !v)}
      className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-[10px] font-medium transition ${
        showTable
          ? 'border-sky-500/60 bg-sky-500/15 text-sky-700 dark:text-sky-300'
          : 'border-slate-200 bg-slate-50 text-slate-600 hover:border-slate-400 dark:border-slate-700 dark:bg-slate-950/70 dark:text-slate-300'
      }`}
    >
      <Table2 className="h-3 w-3" />
      {showTable ? 'Chart' : 'Data / CSV'}
    </button>
  );

  if (block.type === 'hero_briefing') {
    return <HeroBriefingCard block={block} />;
  }

  const handlePin = onPin ? () => onPin(block.title, block) : undefined;

  switch (block.type) {
    case 'population_pyramid':
      return (
        <CardFrame
          actLabel={block.act_label}
          title={block.title}
          subtitle={block.subtitle}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
        >
          <PopulationPyramidView block={block} theme={theme} />
        </CardFrame>
      );

    case 'treemap':
      return (
        <CardFrame
          actLabel={block.act_label}
          title={block.title}
          subtitle={block.subtitle}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
        >
          <TreemapView block={block} theme={theme} />
        </CardFrame>
      );

    case 'choropleth_map':
      return (
        <CardFrame
          actLabel={block.act_label}
          title={block.title}
          subtitle={block.subtitle}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
        >
          <ChoroplethMapView block={block} theme={theme} />
        </CardFrame>
      );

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
                  className="rounded-xl border border-slate-200 bg-slate-50/90 p-3.5 transition hover:border-slate-300 dark:border-slate-800 dark:bg-slate-950/60 dark:hover:border-slate-700"
                >
                  <div className="text-[11px] font-medium uppercase tracking-wider text-slate-500 dark:text-slate-400">
                    {item.label}
                  </div>
                  <div className="mt-1.5 flex items-baseline gap-2">
                    <span className="text-2xl font-bold tracking-tight text-slate-900 tabular-nums dark:text-white">
                      {item.value}
                    </span>
                    {item.delta && (
                      <span
                        className={`rounded-full border px-2 py-0.5 text-[10px] font-medium ${tone}`}
                      >
                        {item.delta}
                      </span>
                    )}
                  </div>
                  {item.sublabel && (
                    <div
                      className="mt-1 text-[11px] text-slate-500 dark:text-slate-400 truncate"
                      title={item.sublabel}
                    >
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
          actLabel={block.act_label}
          title={block.title}
          subtitle={block.subtitle}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
          headerActions={
            <>
              {pngBtn}
              {tableToggleBtn}
            </>
          }
        >
          <StandardChart
            block={block}
            theme={theme}
            showTable={showTable}
            onChartReady={(c) => {
              chartInstRef.current = c;
            }}
          />
        </CardFrame>
      );

    case 'scatter_matrix':
      return (
        <CardFrame
          actLabel={block.act_label}
          title={block.title}
          subtitle={block.subtitle}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
          headerActions={tableToggleBtn}
        >
          <ScatterMatrixChart block={block} theme={theme} showTable={showTable} />
        </CardFrame>
      );

    case 'funding_gap_bars':
      return (
        <CardFrame
          actLabel={block.act_label}
          title={block.title}
          subtitle={block.subtitle}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
          headerActions={tableToggleBtn}
        >
          <FundingGapBarsView block={block} showTable={showTable} />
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
          <SankeyChart block={block} theme={theme} />
        </CardFrame>
      );

    case 'flow_map':
      return (
        <CardFrame
          actLabel={block.act_label}
          title={block.title}
          subtitle={block.subtitle}
          citation={block.citation}
          onPin={handlePin}
          onUnpin={onUnpin}
          isPinnedView={isPinnedView}
        >
          <FlowMapCard flows={block.flows} period={block.citation.period} theme={theme} />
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
                className="flex flex-col justify-between rounded-xl border border-slate-200 bg-slate-50/90 p-3 transition hover:border-slate-300 dark:border-slate-800 dark:bg-slate-950/60 dark:hover:border-slate-700"
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="flex items-start gap-2">
                    <div className="mt-0.5 rounded-lg bg-sky-500/10 p-1.5 text-sky-600 dark:bg-slate-800/90 dark:text-sky-400">
                      <Building2 className="h-3.5 w-3.5" />
                    </div>
                    <div>
                      <div className="text-xs font-semibold text-slate-900 leading-snug dark:text-slate-100">
                        {ent.name}
                      </div>
                      <div className="text-[11px] text-slate-500 dark:text-slate-400">
                        {ent.role}
                      </div>
                    </div>
                  </div>
                  <div className="text-right">
                    <div className="font-mono text-sm font-bold text-emerald-600 dark:text-emerald-400">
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
                        className="rounded bg-slate-200/80 px-1.5 py-0.5 text-[10px] text-slate-700 dark:bg-slate-800/80 dark:text-slate-300"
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
                      className="text-[10px] text-sky-600 hover:underline inline-flex items-center gap-0.5 dark:text-sky-400"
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
          actLabel={block.act_label}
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
                className="block rounded-xl border border-slate-200 bg-slate-50/90 p-3 transition hover:border-sky-500/60 hover:bg-sky-50/40 dark:border-slate-800 dark:bg-slate-950/60 dark:hover:border-sky-500/50 dark:hover:bg-slate-900"
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="flex items-start gap-2">
                    <Newspaper className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-500 dark:text-amber-400" />
                    <h4 className="text-xs font-semibold text-slate-900 leading-snug dark:text-slate-100">
                      {item.title}
                    </h4>
                  </div>
                  <ExternalLink className="h-3.5 w-3.5 shrink-0 text-slate-400 dark:text-slate-500" />
                </div>
                {item.summary && (
                  <p className="mt-1.5 pl-5 text-[11px] leading-relaxed text-slate-600 dark:text-slate-400">
                    {item.summary}
                  </p>
                )}
                <div className="mt-2 flex items-center gap-3 pl-5 text-[10px] text-slate-500">
                  <span className="font-medium text-slate-700 dark:text-slate-300">
                    {item.source}
                  </span>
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

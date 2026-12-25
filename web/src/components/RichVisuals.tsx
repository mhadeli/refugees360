import { useMemo, useRef, useState } from 'react';
import type * as echarts from 'echarts';
import { ImageDown, Table2 } from 'lucide-react';

import type { TableColumn, VisualBlock } from '../types';
import { formatCompact, formatNumber } from '../lib/api';
import { ensureWorldMapRegistered } from '../lib/worldMap';
import { EChartBox, downloadChartPng } from './EChartBox';
import { DataTableCard } from './DataTableCard';

/* -------------------------------------------------------------------------- */
/* 1. POPULATION PYRAMID (Diverging Butterfly + Grouped Bar + Gender Donut)   */
/* -------------------------------------------------------------------------- */

type PyramidViewMode = 'pyramid' | 'bar' | 'gender_split' | 'table';

export function PopulationPyramidView({
  block,
  theme,
}: {
  block: Extract<VisualBlock, { type: 'population_pyramid' }>;
  theme: 'dark' | 'light';
}) {
  const isDark = theme === 'dark';
  const initialMode: PyramidViewMode =
    block.preferred_view === 'bar'
      ? 'bar'
      : block.preferred_view === 'gender_split'
        ? 'gender_split'
        : 'pyramid';

  const [mode, setMode] = useState<PyramidViewMode>(initialMode);
  const chartRef = useRef<echarts.ECharts | null>(null);

  const total = Math.max(block.total, 1);
  const pctFemale = (block.female_total / total) * 100;
  const pctMale = (block.male_total / total) * 100;
  const pctChildren = (block.children_total / total) * 100;
  const sexRatio =
    block.female_total > 0 ? Math.round((block.male_total / block.female_total) * 100) : 0;

  const option = useMemo<echarts.EChartsCoreOption>(() => {
    const tooltipBg = isDark ? 'rgba(15, 23, 42, 0.96)' : 'rgba(255, 255, 255, 0.98)';
    const tooltipBorder = isDark ? '#334155' : '#cbd5e1';
    const tooltipText = isDark ? '#f8fafc' : '#0f172a';
    const axisMuted = isDark ? '#94a3b8' : '#475569';
    const axisLabel = isDark ? '#e2e8f0' : '#0f172a';
    const splitLine = isDark ? 'rgba(148,163,184,0.10)' : 'rgba(15,23,42,0.08)';
    const femaleColor = isDark ? '#ef4444' : '#dc2626';
    const maleColor = isDark ? '#38bdf8' : '#0284c7';

    if (mode === 'gender_split') {
      const adultsFemale = (block.female[3] ?? 0) + (block.female[4] ?? 0);
      const adultsMale = (block.male[3] ?? 0) + (block.male[4] ?? 0);
      const kidsFemale = (block.female[0] ?? 0) + (block.female[1] ?? 0) + (block.female[2] ?? 0);
      const kidsMale = (block.male[0] ?? 0) + (block.male[1] ?? 0) + (block.male[2] ?? 0);

      return {
        backgroundColor: 'transparent',
        tooltip: {
          trigger: 'item',
          backgroundColor: tooltipBg,
          borderColor: tooltipBorder,
          textStyle: { color: tooltipText, fontSize: 12 },
          formatter: (p: { name: string; value: number; percent: number }) =>
            `<b>${p.name}</b><br/>${formatNumber(p.value)} people (${p.percent.toFixed(1)}%)`,
        },
        legend: { bottom: 0, textStyle: { color: axisMuted, fontSize: 11 } },
        series: [
          {
            name: 'Gender',
            type: 'pie',
            radius: ['28%', '48%'],
            label: {
              position: 'inside',
              color: '#ffffff',
              fontSize: 11,
              fontWeight: 700,
              formatter: '{b}\n{d}%',
            },
            data: [
              { name: 'Female', value: block.female_total, itemStyle: { color: femaleColor } },
              { name: 'Male', value: block.male_total, itemStyle: { color: maleColor } },
            ],
          },
          {
            name: 'Age × Gender',
            type: 'pie',
            radius: ['56%', '76%'],
            label: {
              color: axisLabel,
              fontSize: 11,
              formatter: (p: { name: string; percent: number }) =>
                `${p.name} · ${p.percent.toFixed(1)}%`,
            },
            data: [
              { name: 'Girls (<18)', value: kidsFemale, itemStyle: { color: '#f87171' } },
              { name: 'Women (18+)', value: adultsFemale, itemStyle: { color: femaleColor } },
              { name: 'Boys (<18)', value: kidsMale, itemStyle: { color: '#7dd3fc' } },
              { name: 'Men (18+)', value: adultsMale, itemStyle: { color: maleColor } },
            ],
          },
        ],
      };
    }

    if (mode === 'bar') {
      return {
        backgroundColor: 'transparent',
        tooltip: {
          trigger: 'axis',
          axisPointer: { type: 'shadow' },
          backgroundColor: tooltipBg,
          borderColor: tooltipBorder,
          textStyle: { color: tooltipText, fontSize: 12 },
          valueFormatter: (v: unknown) => formatNumber(Number(v ?? 0)),
        },
        legend: { top: 0, left: 0, textStyle: { color: axisMuted, fontSize: 11 } },
        grid: { top: 36, left: 56, right: 20, bottom: 28 },
        xAxis: {
          type: 'category',
          data: block.cohorts,
          axisLabel: { color: axisLabel, fontSize: 11.5, fontWeight: 600 },
          axisLine: { lineStyle: { color: isDark ? '#334155' : '#cbd5e1' } },
          axisTick: { show: false },
        },
        yAxis: {
          type: 'value',
          axisLabel: {
            color: axisMuted,
            fontSize: 11,
            formatter: (v: number) => formatCompact(v, 'people'),
          },
          splitLine: { lineStyle: { color: splitLine } },
        },
        series: [
          {
            name: 'Female',
            type: 'bar',
            barMaxWidth: 28,
            itemStyle: { color: femaleColor, borderRadius: [4, 4, 0, 0] },
            data: block.female,
          },
          {
            name: 'Male',
            type: 'bar',
            barMaxWidth: 28,
            itemStyle: { color: maleColor, borderRadius: [4, 4, 0, 0] },
            data: block.male,
          },
        ],
      };
    }

    // Default: Genuine Diverging Butterfly Population Pyramid (Female left, Male right)
    const maxCohort = Math.max(...block.female, ...block.male, 1);
    const axisExtent = Math.ceil((maxCohort * 1.32) / 1000) * 1000 || maxCohort * 1.35;

    return {
      backgroundColor: 'transparent',
      tooltip: {
        trigger: 'axis',
        axisPointer: { type: 'shadow' },
        backgroundColor: tooltipBg,
        borderColor: tooltipBorder,
        textStyle: { color: tooltipText, fontSize: 12 },
        formatter: (params: Array<{ seriesName: string; value: number; name: string }>) => {
          if (!Array.isArray(params) || params.length === 0) return '';
          const cohort = params[0].name;
          const lines = params.map((p) => {
            const abs = Math.abs(p.value);
            const share = (abs / total) * 100;
            const dot = p.seriesName === 'Female' ? femaleColor : maleColor;
            return `<div style="display:flex;justify-content:space-between;gap:16px">
              <span><span style="display:inline-block;width:8px;height:8px;border-radius:99px;background:${dot};margin-right:6px"></span>${p.seriesName}</span>
              <span style="font-family:monospace;font-weight:600">${formatNumber(abs)} (${share.toFixed(1)}%)</span>
            </div>`;
          });
          return `<div style="font-weight:700;margin-bottom:4px">Age ${cohort}</div>${lines.join('')}`;
        },
      },
      legend: {
        top: 0,
        textStyle: { color: axisMuted, fontSize: 11, fontWeight: 600 },
        data: ['Female', 'Male'],
      },
      grid: { top: 38, left: 68, right: 68, bottom: 32 },
      xAxis: {
        type: 'value',
        min: -axisExtent,
        max: axisExtent,
        axisLabel: {
          color: axisMuted,
          fontSize: 10.5,
          formatter: (v: number) => formatCompact(Math.abs(v), 'people'),
        },
        splitLine: { lineStyle: { color: splitLine } },
        axisLine: { show: false },
      },
      yAxis: {
        type: 'category',
        data: block.cohorts,
        axisTick: { show: false },
        axisLine: {
          show: true,
          lineStyle: { color: isDark ? '#475569' : '#94a3b8', width: 1.5 },
        },
        axisLabel: {
          color: axisLabel,
          fontSize: 11.5,
          fontWeight: 700,
          margin: 10,
        },
      },
      series: [
        {
          name: 'Female',
          type: 'bar',
          stack: 'pyramid',
          barMaxWidth: 26,
          itemStyle: { color: femaleColor, borderRadius: [4, 0, 0, 4] },
          label: {
            show: true,
            position: 'left',
            distance: 6,
            color: isDark ? '#fca5a5' : '#b91c1c',
            fontSize: 10.5,
            fontWeight: 600,
            fontFamily: 'monospace',
            formatter: (p: { value: number }) => {
              const abs = Math.abs(p.value);
              const pct = (abs / total) * 100;
              return `${formatCompact(abs, 'people')} (${pct.toFixed(0)}%)`;
            },
          },
          data: block.female.map((v) => -v),
        },
        {
          name: 'Male',
          type: 'bar',
          stack: 'pyramid',
          barMaxWidth: 26,
          itemStyle: { color: maleColor, borderRadius: [0, 4, 4, 0] },
          label: {
            show: true,
            position: 'right',
            distance: 6,
            color: isDark ? '#7dd3fc' : '#0369a1',
            fontSize: 10.5,
            fontWeight: 600,
            fontFamily: 'monospace',
            formatter: (p: { value: number }) => {
              const abs = Math.abs(p.value);
              const pct = (abs / total) * 100;
              return `${formatCompact(abs, 'people')} (${pct.toFixed(0)}%)`;
            },
          },
          data: block.male,
        },
      ],
    };
  }, [block, isDark, mode, total]);

  const tableCols: TableColumn[] = [
    { key: 'cohort', label: 'Age Cohort', align: 'left', format: 'text' },
    { key: 'female', label: 'Female', align: 'right', format: 'number' },
    { key: 'male', label: 'Male', align: 'right', format: 'number' },
    { key: 'subtotal', label: 'Total', align: 'right', format: 'number' },
    { key: 'share', label: 'Share %', align: 'right', format: 'percent' },
  ];
  const tableRows = block.cohorts.map((c, idx) => {
    const f = block.female[idx] ?? 0;
    const m = block.male[idx] ?? 0;
    const sub = f + m;
    return { cohort: c, female: f, male: m, subtotal: sub, share: (sub / total) * 100 };
  });

  return (
    <div>
      {/* Demographic Summary Strip + View Switcher + PNG Export */}
      <div className="mb-4 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-slate-200 bg-slate-50 px-3.5 py-2.5 dark:border-slate-800 dark:bg-slate-950/60">
        <div className="flex flex-wrap items-center gap-4 text-xs">
          <div>
            <span className="text-slate-500 dark:text-slate-400">Female: </span>
            <strong className="font-mono text-red-600 dark:text-red-400">
              {pctFemale.toFixed(1)}%
            </strong>
          </div>
          <div>
            <span className="text-slate-500 dark:text-slate-400">Male: </span>
            <strong className="font-mono text-sky-600 dark:text-sky-400">
              {pctMale.toFixed(1)}%
            </strong>
          </div>
          <div>
            <span className="text-slate-500 dark:text-slate-400">Under 18: </span>
            <strong className="font-mono text-slate-900 dark:text-white">
              {pctChildren.toFixed(1)}%
            </strong>
          </div>
          <div className="hidden sm:block">
            <span className="text-slate-500 dark:text-slate-400">Sex Ratio: </span>
            <strong className="font-mono text-slate-900 dark:text-white">{sexRatio}M : 100F</strong>
          </div>
        </div>

        <div className="flex items-center gap-1.5">
          <div className="inline-flex rounded-lg border border-slate-200 bg-white p-0.5 text-[11px] dark:border-slate-700 dark:bg-slate-900">
            {(
              [
                ['pyramid', 'Pyramid'],
                ['bar', 'Grouped Bar'],
                ['gender_split', 'Donut'],
                ['table', 'CSV'],
              ] as const
            ).map(([key, label]) => (
              <button
                key={key}
                onClick={() => setMode(key)}
                className={`rounded-md px-2 py-1 font-medium transition ${
                  mode === key
                    ? 'bg-slate-900 text-white dark:bg-slate-700'
                    : 'text-slate-500 hover:text-slate-900 dark:text-slate-400 dark:hover:text-white'
                }`}
              >
                {label}
              </button>
            ))}
          </div>
          {mode !== 'table' && (
            <button
              onClick={() => downloadChartPng(chartRef.current, block.title, isDark)}
              title="Download 2× PNG image"
              className="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2 py-1 text-[11px] font-medium text-slate-600 hover:border-sky-500 hover:text-sky-600 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300"
            >
              <ImageDown className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
      </div>

      {mode === 'table' ? (
        <DataTableCard title={block.title} columns={tableCols} rows={tableRows} />
      ) : (
        <EChartBox
          option={option}
          height={340}
          onChartReady={(c) => {
            chartRef.current = c;
          }}
        />
      )}
    </div>
  );
}

/* -------------------------------------------------------------------------- */
/* 2. PROPORTIONAL TREEMAP (with Bar & CSV switcher + PNG Export)             */
/* -------------------------------------------------------------------------- */

export function TreemapView({
  block,
  theme,
}: {
  block: Extract<VisualBlock, { type: 'treemap' }>;
  theme: 'dark' | 'light';
}) {
  const isDark = theme === 'dark';
  const [mode, setMode] = useState<'treemap' | 'bar' | 'table'>('treemap');
  const chartRef = useRef<echarts.ECharts | null>(null);

  const total = Math.max(
    block.items.reduce((s, it) => s + it.value, 0),
    1,
  );

  const option = useMemo<echarts.EChartsCoreOption>(() => {
    const tooltipBg = isDark ? 'rgba(15, 23, 42, 0.96)' : 'rgba(255, 255, 255, 0.98)';
    const tooltipBorder = isDark ? '#334155' : '#cbd5e1';
    const tooltipText = isDark ? '#f8fafc' : '#0f172a';
    const axisMuted = isDark ? '#94a3b8' : '#475569';
    const axisLabel = isDark ? '#e2e8f0' : '#0f172a';

    if (mode === 'bar') {
      const top = block.items.slice(0, 14);
      const rev = [...top].reverse();
      return {
        backgroundColor: 'transparent',
        tooltip: {
          trigger: 'axis',
          axisPointer: { type: 'shadow' },
          backgroundColor: tooltipBg,
          borderColor: tooltipBorder,
          textStyle: { color: tooltipText, fontSize: 12 },
          valueFormatter: (v: unknown) => formatCompact(Number(v ?? 0), block.unit),
        },
        grid: { top: 14, left: 136, right: 64, bottom: 24 },
        xAxis: {
          type: 'value',
          axisLabel: {
            color: axisMuted,
            fontSize: 10.5,
            formatter: (v: number) => formatCompact(v, block.unit),
          },
          splitLine: {
            lineStyle: { color: isDark ? 'rgba(148,163,184,0.1)' : 'rgba(15,23,42,0.08)' },
          },
        },
        yAxis: {
          type: 'category',
          data: rev.map((i) => i.name),
          axisLabel: { color: axisLabel, fontSize: 11, width: 128, overflow: 'truncate' },
          axisLine: { show: false },
          axisTick: { show: false },
        },
        series: [
          {
            type: 'bar',
            barMaxWidth: 20,
            data: rev.map((i, idx) => ({
              value: i.value,
              itemStyle: {
                color: idx >= rev.length - 3 ? '#dc2626' : '#0284c7',
                borderRadius: [0, 4, 4, 0],
              },
            })),
            label: {
              show: true,
              position: 'right',
              color: axisLabel,
              fontSize: 10.5,
              fontFamily: 'monospace',
              formatter: (p: { value: number }) => formatCompact(p.value, block.unit),
            },
          },
        ],
      };
    }

    // Restrained editorial treemap palette (top leaders in vermilion/coral, descending into cool slate-blues)
    const palette = isDark
      ? ['#dc2626', '#b91c1c', '#0284c7', '#0369a1', '#334155', '#475569', '#1e293b']
      : ['#dc2626', '#ef4444', '#0284c7', '#0ea5e9', '#475569', '#64748b', '#94a3b8'];

    return {
      backgroundColor: 'transparent',
      tooltip: {
        backgroundColor: tooltipBg,
        borderColor: tooltipBorder,
        textStyle: { color: tooltipText, fontSize: 12 },
        formatter: (p: { name: string; value: number }) => {
          const share = ((p.value ?? 0) / total) * 100;
          return `<b>${p.name}</b><br/>${formatCompact(p.value ?? 0, block.unit)} (${share.toFixed(1)}% share)`;
        },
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
            lineHeight: 16,
            formatter: (p: { name: string; value: number }) => {
              const share = (p.value / total) * 100;
              return `${p.name}\n${formatCompact(p.value, block.unit)} (${share.toFixed(0)}%)`;
            },
          },
          data: block.items.map((item, idx) => ({
            name: item.name,
            value: item.value,
            itemStyle: { color: palette[Math.min(idx, palette.length - 1)] },
          })),
        },
      ],
    };
  }, [block, isDark, mode, total]);

  const cols: TableColumn[] = [
    { key: 'name', label: 'Entity / Country', align: 'left', format: 'text' },
    {
      key: 'value',
      label: block.unit === 'usd' ? 'Amount (USD)' : 'Population',
      align: 'right',
      format: block.unit === 'usd' ? 'currency' : 'number',
    },
    { key: 'share', label: 'Share %', align: 'right', format: 'percent' },
  ];
  const rows = block.items.map((it) => ({
    name: it.name,
    value: it.value,
    share: (it.value / total) * 100,
  }));

  return (
    <div>
      <div className="mb-3 flex items-center justify-end gap-1.5">
        <div className="inline-flex rounded-lg border border-slate-200 bg-slate-50 p-0.5 text-[11px] dark:border-slate-700 dark:bg-slate-900">
          {(
            [
              ['treemap', 'Treemap'],
              ['bar', 'Bar'],
              ['table', 'CSV'],
            ] as const
          ).map(([k, lbl]) => (
            <button
              key={k}
              onClick={() => setMode(k)}
              className={`rounded-md px-2.5 py-1 font-medium transition ${
                mode === k
                  ? 'bg-slate-900 text-white dark:bg-slate-700'
                  : 'text-slate-500 hover:text-slate-900 dark:text-slate-400 dark:hover:text-white'
              }`}
            >
              {lbl}
            </button>
          ))}
        </div>
        {mode !== 'table' && (
          <button
            onClick={() => downloadChartPng(chartRef.current, block.title, isDark)}
            title="Download 2× PNG image"
            className="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2 py-1 text-[11px] font-medium text-slate-600 hover:border-sky-500 hover:text-sky-600 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300"
          >
            <ImageDown className="h-3.5 w-3.5" />
          </button>
        )}
      </div>

      {mode === 'table' ? (
        <DataTableCard title={block.title} columns={cols} rows={rows} />
      ) : (
        <EChartBox
          option={option}
          height={370}
          onChartReady={(c) => {
            chartRef.current = c;
          }}
        />
      )}
    </div>
  );
}

/* -------------------------------------------------------------------------- */
/* 3. WORLD CHOROPLETH MAP (Antimeridian-fixed + Treemap/Bar/CSV switch)      */
/* -------------------------------------------------------------------------- */

export function ChoroplethMapView({
  block,
  theme,
}: {
  block: Extract<VisualBlock, { type: 'choropleth_map' }>;
  theme: 'dark' | 'light';
}) {
  ensureWorldMapRegistered();

  const isDark = theme === 'dark';
  const [mode, setMode] = useState<'map' | 'bar' | 'table'>('map');
  const chartRef = useRef<echarts.ECharts | null>(null);

  const total = Math.max(
    block.items.reduce((s, it) => s + it.value, 0),
    1,
  );
  const maxVal = Math.max(...block.items.map((i) => i.value), 1);

  const option = useMemo<echarts.EChartsCoreOption>(() => {
    const tooltipBg = isDark ? 'rgba(15, 23, 42, 0.96)' : 'rgba(255, 255, 255, 0.98)';
    const tooltipBorder = isDark ? '#334155' : '#cbd5e1';
    const tooltipText = isDark ? '#f8fafc' : '#0f172a';
    const axisMuted = isDark ? '#94a3b8' : '#475569';
    const axisLabel = isDark ? '#e2e8f0' : '#0f172a';

    if (mode === 'bar') {
      const top = [...block.items].sort((a, b) => b.value - a.value).slice(0, 14).reverse();
      return {
        backgroundColor: 'transparent',
        tooltip: {
          trigger: 'axis',
          axisPointer: { type: 'shadow' },
          backgroundColor: tooltipBg,
          borderColor: tooltipBorder,
          textStyle: { color: tooltipText, fontSize: 12 },
          valueFormatter: (v: unknown) => formatCompact(Number(v ?? 0), block.unit),
        },
        grid: { top: 14, left: 132, right: 64, bottom: 24 },
        xAxis: {
          type: 'value',
          axisLabel: {
            color: axisMuted,
            fontSize: 10.5,
            formatter: (v: number) => formatCompact(v, block.unit),
          },
          splitLine: {
            lineStyle: { color: isDark ? 'rgba(148,163,184,0.1)' : 'rgba(15,23,42,0.08)' },
          },
        },
        yAxis: {
          type: 'category',
          data: top.map((i) => i.name),
          axisLabel: { color: axisLabel, fontSize: 11 },
          axisLine: { show: false },
          axisTick: { show: false },
        },
        series: [
          {
            type: 'bar',
            barMaxWidth: 20,
            itemStyle: { color: '#dc2626', borderRadius: [0, 4, 4, 0] },
            label: {
              show: true,
              position: 'right',
              color: axisLabel,
              fontSize: 10.5,
              fontFamily: 'monospace',
              formatter: (p: { value: number }) => formatCompact(p.value, block.unit),
            },
            data: top.map((i) => i.value),
          },
        ],
      };
    }

    return {
      backgroundColor: isDark ? '#0d1626' : '#e6f0f8',
      tooltip: {
        trigger: 'item',
        backgroundColor: tooltipBg,
        borderColor: tooltipBorder,
        textStyle: { color: tooltipText, fontSize: 12 },
        formatter: (params: { name: string; value?: number; data?: { displayName?: string } }) => {
          const val = params.value;
          const label = params.data?.displayName || params.name;
          if (!val || Number.isNaN(val)) {
            return `<b>${label}</b><br/><span style="color:${axisMuted}">No reported data</span>`;
          }
          const share = (val / total) * 100;
          return `<b>${label}</b><br/>${block.metric_label}: <b>${formatNumber(val)}</b> (${share.toFixed(1)}%)`;
        },
      },
      visualMap: {
        type: 'continuous',
        min: 0,
        max: maxVal,
        left: 16,
        bottom: 16,
        orient: 'horizontal',
        calculable: true,
        text: [formatCompact(maxVal, block.unit), '0'],
        textStyle: { color: axisLabel, fontSize: 10 },
        inRange: {
          color: isDark
            ? ['#1e293b', '#3b2434', '#991b1b', '#dc2626', '#f87171']
            : ['#f1f5f9', '#fecdd3', '#fb7185', '#e11d48', '#881337'],
        },
      },
      series: [
        {
          name: block.metric_label,
          type: 'map',
          map: 'world',
          roam: true,
          zoom: 1.22,
          center: [15, 18],
          itemStyle: {
            areaColor: isDark ? '#1e2a3d' : '#ffffff',
            borderColor: isDark ? '#475569' : '#94a3b8',
            borderWidth: 0.7,
          },
          emphasis: {
            label: { show: false },
            itemStyle: {
              areaColor: '#0284c7',
              borderColor: '#ffffff',
              borderWidth: 1.2,
            },
          },
          data: block.items.map((item) => ({
            name: item.map_name,
            displayName: item.name,
            value: item.value,
          })),
        },
      ],
    };
  }, [block, isDark, maxVal, mode, total]);

  const cols: TableColumn[] = [
    { key: 'name', label: 'Country', align: 'left', format: 'text' },
    { key: 'iso3', label: 'ISO3', align: 'left', format: 'text' },
    { key: 'value', label: block.metric_label, align: 'right', format: 'number' },
    { key: 'share', label: 'Share %', align: 'right', format: 'percent' },
  ];
  const rows = block.items.map((it) => ({
    name: it.name,
    iso3: it.iso3,
    value: it.value,
    share: (it.value / total) * 100,
  }));

  return (
    <div>
      <div className="mb-3 flex items-center justify-between gap-2">
        <span className="text-[11px] text-slate-500 dark:text-slate-400">
          {block.items.length} countries shaded · Drag to pan, scroll to zoom
        </span>
        <div className="flex items-center gap-1.5">
          <div className="inline-flex rounded-lg border border-slate-200 bg-slate-50 p-0.5 text-[11px] dark:border-slate-700 dark:bg-slate-900">
            {(
              [
                ['map', 'World Map'],
                ['bar', 'Top Bars'],
                ['table', 'CSV'],
              ] as const
            ).map(([k, lbl]) => (
              <button
                key={k}
                onClick={() => setMode(k)}
                className={`rounded-md px-2.5 py-1 font-medium transition ${
                  mode === k
                    ? 'bg-slate-900 text-white dark:bg-slate-700'
                    : 'text-slate-500 hover:text-slate-900 dark:text-slate-400 dark:hover:text-white'
                }`}
              >
                {lbl}
              </button>
            ))}
          </div>
          {mode !== 'table' && (
            <button
              onClick={() => downloadChartPng(chartRef.current, block.title, isDark)}
              title="Download 2× PNG image"
              className="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-white px-2 py-1 text-[11px] font-medium text-slate-600 hover:border-sky-500 hover:text-sky-600 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300"
            >
              <ImageDown className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
      </div>

      {mode === 'table' ? (
        <DataTableCard title={block.title} columns={cols} rows={rows} />
      ) : (
        <div className="overflow-hidden rounded-xl border border-slate-200 dark:border-slate-800">
          <EChartBox
            option={option}
            height={420}
            onChartReady={(c) => {
              chartRef.current = c;
            }}
          />
        </div>
      )}
    </div>
  );
}

export function TableBadgeIcon() {
  return <Table2 className="h-3 w-3" />;
}

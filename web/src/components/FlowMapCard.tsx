import { useMemo } from 'react';
import * as echarts from 'echarts';
import { feature } from 'topojson-client';
import worldAtlas from 'world-atlas/countries-110m.json';

import type { FlowArc } from '../types';
import { formatCompact } from '../lib/api';
import { EChartBox } from './EChartBox';

let worldRegistered = false;

function ensureWorldMapRegistered() {
  if (worldRegistered) return;
  const topology = worldAtlas as unknown as Parameters<typeof feature>[0] & {
    objects: { countries: Parameters<typeof feature>[1] };
  };
  const geoJson = feature(topology, topology.objects.countries);
  echarts.registerMap('world', geoJson as Parameters<typeof echarts.registerMap>[1]);
  worldRegistered = true;
}

export function FlowMapCard({ flows }: { flows: FlowArc[] }) {
  ensureWorldMapRegistered();

  const option = useMemo<echarts.EChartsCoreOption>(() => {
    const maxVal = Math.max(...flows.map((f) => f.value), 1);

    const nodeMap = new Map<
      string,
      { name: string; coords: [number, number]; role: 'origin' | 'host' | 'both'; volume: number }
    >();

    for (const f of flows) {
      const prevFrom = nodeMap.get(f.from_iso3);
      nodeMap.set(f.from_iso3, {
        name: f.from_name,
        coords: f.from_coords,
        role: prevFrom && prevFrom.role !== 'origin' ? 'both' : 'origin',
        volume: (prevFrom?.volume ?? 0) + f.value,
      });

      const prevTo = nodeMap.get(f.to_iso3);
      nodeMap.set(f.to_iso3, {
        name: f.to_name,
        coords: f.to_coords,
        role: prevTo && prevTo.role !== 'host' ? 'both' : 'host',
        volume: (prevTo?.volume ?? 0) + f.value,
      });
    }

    const linesData = flows.map((f) => {
      const ratio = Math.max(0.15, Math.sqrt(f.value / maxVal));
      return {
        fromName: f.from_name,
        toName: f.to_name,
        coords: [f.from_coords, f.to_coords],
        value: f.value,
        lineStyle: {
          width: 1.2 + ratio * 3.8,
          opacity: 0.45 + ratio * 0.45,
          curveness: 0.22,
          color: ratio > 0.65 ? '#f59e0b' : '#38bdf8',
        },
      };
    });

    const pointsData = Array.from(nodeMap.values()).map((n) => ({
      name: n.name,
      value: [n.coords[0], n.coords[1], n.volume],
      role: n.role,
      itemStyle: {
        color: n.role === 'origin' ? '#f43f5e' : n.role === 'host' ? '#10b981' : '#f59e0b',
      },
      symbolSize: Math.max(6, Math.min(18, 6 + Math.sqrt(n.volume / maxVal) * 12)),
    }));

    return {
      backgroundColor: 'transparent',
      tooltip: {
        trigger: 'item',
        backgroundColor: '#0f172a',
        borderColor: '#334155',
        textStyle: { color: '#f8fafc', fontSize: 12 },
        formatter: (params: Record<string, unknown>) => {
          if (params.seriesType === 'lines') {
            const d = params.data as { fromName: string; toName: string; value: number };
            return `<div style="font-weight:600;margin-bottom:2px">${d.fromName} → ${d.toName}</div>
                    <div style="color:#38bdf8">${formatCompact(d.value, 'people')} displaced</div>`;
          }
          const d = params.data as { name: string; value: [number, number, number]; role: string };
          if (d?.value) {
            const roleLabel =
              d.role === 'origin'
                ? 'Origin Country'
                : d.role === 'host'
                  ? 'Host / Asylum Country'
                  : 'Origin & Host';
            return `<div style="font-weight:600">${d.name}</div>
                    <div style="color:#94a3b8;font-size:11px">${roleLabel}</div>
                    <div style="color:#e2e8f0;margin-top:2px">Corridor volume: ${formatCompact(d.value[2], 'people')}</div>`;
          }
          return '';
        },
      },
      geo: {
        map: 'world',
        roam: true,
        zoom: 1.25,
        center: [18, 22],
        itemStyle: {
          areaColor: '#1e293b',
          borderColor: '#334155',
          borderWidth: 0.7,
        },
        emphasis: {
          itemStyle: {
            areaColor: '#334155',
          },
          label: { show: false },
        },
      },
      series: [
        {
          name: 'Corridors',
          type: 'lines',
          coordinateSystem: 'geo',
          zlevel: 2,
          effect: {
            show: true,
            period: 5,
            trailLength: 0.25,
            symbol: 'arrow',
            symbolSize: 5,
            color: '#f8fafc',
          },
          data: linesData,
        },
        {
          name: 'Countries',
          type: 'effectScatter',
          coordinateSystem: 'geo',
          zlevel: 3,
          rippleEffect: { brushType: 'stroke', scale: 2.6 },
          label: {
            show: true,
            position: 'right',
            formatter: '{b}',
            color: '#cbd5e1',
            fontSize: 10,
            distance: 4,
          },
          data: pointsData,
        },
      ],
    };
  }, [flows]);

  return (
    <div>
      <EChartBox option={option} height={410} />
      <div className="mt-2 flex flex-wrap items-center gap-4 text-[11px] text-slate-400">
        <span className="inline-flex items-center gap-1.5">
          <span className="h-2.5 w-2.5 rounded-full bg-rose-500" /> Origin Country
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="h-2.5 w-2.5 rounded-full bg-emerald-500" /> Host / Asylum Country
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="h-2.5 w-2.5 rounded-full bg-amber-500" /> Both Origin &amp; Host
        </span>
        <span className="ml-auto text-slate-500">Scroll to zoom · Drag to pan</span>
      </div>
    </div>
  );
}

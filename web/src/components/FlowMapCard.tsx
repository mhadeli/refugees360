import { useEffect, useMemo, useRef, useState } from 'react';
import * as echarts from 'echarts';
import { feature } from 'topojson-client';
import worldAtlas from 'world-atlas/countries-110m.json';
import {
  ArrowRight,
  Loader2,
  Maximize2,
  Minimize2,
  Pause,
  Play,
  Sparkles,
  X,
} from 'lucide-react';

import type { FlowArc } from '../types';
import {
  fetchCorridorsByYear,
  fetchCorridorsTimeline,
  formatCompact,
  formatNumber,
  type TimelineYearPoint,
} from '../lib/api';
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

type MapPerspective = 'origin' | 'asylum';

const RED_ORIGIN = '#ff3b5c';
const RED_SOFT = 'rgba(255, 59, 92, 0.14)';
const VIOLET_MID = '#a855f7';
const BLUE_ASYLUM = '#00d4ff';
const BLUE_SOFT = 'rgba(0, 212, 255, 0.14)';

// Fixed absolute population references so sizes stay true to headcount across years & filters
const RING_REF_PEOPLE = 6_500_000;
const FLOW_REF_PEOPLE = 2_800_000;

const REGION_VIEWS: {
  id: string;
  label: string;
  center: [number, number];
  zoom: number;
}[] = [
  { id: 'world', label: 'World', center: [16, 18], zoom: 1.24 },
  { id: 'africa', label: 'Africa', center: [22, 4], zoom: 2.8 },
  { id: 'mena', label: 'MENA', center: [40, 28], zoom: 3.6 },
  { id: 'europe', label: 'Europe', center: [18, 50], zoom: 3.6 },
  { id: 'asia', label: 'Asia', center: [82, 24], zoom: 2.8 },
  { id: 'americas', label: 'Americas', center: [-74, 4], zoom: 2.4 },
];

/** True area-proportional circle diameter (area ∝ people). */
function ringDiameterForPeople(people: number): number {
  if (people <= 0) return 5;
  const d = Math.sqrt(people / RING_REF_PEOPLE) * 76;
  return Math.max(7, Math.min(86, d));
}

/** Flow ribbon core stroke width scaled strictly relative to number of people. */
function flowWidthForPeople(people: number, focused: boolean): number {
  if (people <= 0) return 0.7;
  const norm = Math.sqrt(people / FLOW_REF_PEOPLE);
  const scale = focused ? 10.5 : 8.2;
  return Math.max(focused ? 1.0 : 0.75, Math.min(focused ? 13 : 10, norm * scale));
}

function flowOpacityForPeople(people: number, focused: boolean): number {
  const norm = Math.min(1, Math.sqrt(Math.max(people, 0) / FLOW_REF_PEOPLE));
  return focused ? 0.45 + norm * 0.52 : 0.24 + norm * 0.62;
}

/** Deterministic subtle curvature variation so nearby corridors fan gracefully without colliding. */
function corridorCurveness(fromIso: string, toIso: string, idx: number): number {
  const hash =
    (fromIso.charCodeAt(0) * 17 + toIso.charCodeAt(0) * 31 + idx * 7) % 11;
  return 0.16 + hash * 0.018;
}

function makeDirectionalGradient(
  from: [number, number],
  to: [number, number],
  alphaHex = '',
) {
  const dx = to[0] - from[0];
  const dy = to[1] - from[1];
  const x0 = dx >= 0 ? 0 : 1;
  const x1 = dx >= 0 ? 1 : 0;
  const y0 = dy <= 0 ? 0 : 1;
  const y1 = dy <= 0 ? 1 : 0;
  return new echarts.graphic.LinearGradient(x0, y0, x1, y1, [
    { offset: 0, color: `${RED_ORIGIN}${alphaHex}` },
    { offset: 0.52, color: `${VIOLET_MID}${alphaHex}` },
    { offset: 1, color: `${BLUE_ASYLUM}${alphaHex}` },
  ]);
}

interface FlowMapCardProps {
  flows: FlowArc[];
  period?: string;
  enableTimeline?: boolean;
}

export function FlowMapCard({
  flows: initialFlows,
  period,
  enableTimeline = true,
}: FlowMapCardProps) {
  ensureWorldMapRegistered();

  const initialYear = useMemo(() => {
    const parsed = Number.parseInt(period ?? '', 10);
    return Number.isFinite(parsed) && parsed >= 1975 && parsed <= 2030 ? parsed : 2026;
  }, [period]);

  const scopedFilter = useMemo(() => {
    const origins = new Set(initialFlows.map((f) => f.from_iso3));
    const hosts = new Set(initialFlows.map((f) => f.to_iso3));
    if (origins.size === 1 && hosts.size > 1) {
      return { coo: Array.from(origins)[0], coa: undefined };
    }
    if (hosts.size === 1 && origins.size > 1) {
      return { coo: undefined, coa: Array.from(hosts)[0] };
    }
    return { coo: undefined, coa: undefined };
  }, [initialFlows]);

  const [perspective, setPerspective] = useState<MapPerspective>(
    scopedFilter.coa ? 'asylum' : 'origin',
  );
  const [selectedIso, setSelectedIso] = useState<string | null>(
    scopedFilter.coo ?? scopedFilter.coa ?? null,
  );
  const [regionId, setRegionId] = useState<string>('world');
  const [animateStreams, setAnimateStreams] = useState<boolean>(true);
  const [expanded, setExpanded] = useState<boolean>(false);

  const [activeYear, setActiveYear] = useState<number>(initialYear);
  const [activeFlows, setActiveFlows] = useState<FlowArc[]>(initialFlows);
  const [yearLoading, setYearLoading] = useState<boolean>(false);
  const [timeline, setTimeline] = useState<TimelineYearPoint[]>([]);
  const [playing, setPlaying] = useState<boolean>(false);
  const cacheRef = useRef<Map<number, FlowArc[]>>(new Map([[initialYear, initialFlows]]));

  useEffect(() => {
    setActiveFlows(initialFlows);
    setActiveYear(initialYear);
    cacheRef.current.set(initialYear, initialFlows);
  }, [initialFlows, initialYear]);

  useEffect(() => {
    if (!enableTimeline) return;
    let cancelled = false;
    fetchCorridorsTimeline()
      .then((res) => {
        if (!cancelled && res.years.length > 0) {
          setTimeline(res.years);
        }
      })
      .catch(() => null);
    return () => {
      cancelled = true;
    };
  }, [enableTimeline]);

  async function selectYear(year: number) {
    setActiveYear(year);
    const cached = cacheRef.current.get(year);
    if (cached) {
      setActiveFlows(cached);
      return;
    }
    setYearLoading(true);
    try {
      const data = await fetchCorridorsByYear(year, {
        coo: scopedFilter.coo,
        coa: scopedFilter.coa,
        limit: 80,
      });
      cacheRef.current.set(year, data.flows);
      setActiveFlows(data.flows);
    } catch {
      // keep previous flows if request fails
    } finally {
      setYearLoading(false);
    }
  }

  useEffect(() => {
    if (!playing || timeline.length === 0) return;
    const timer = window.setInterval(() => {
      setActiveYear((curr) => {
        const idx = timeline.findIndex((t) => t.year === curr);
        const nextIdx = idx >= 0 && idx < timeline.length - 1 ? idx + 1 : 0;
        const nextYear = timeline[nextIdx].year;
        void selectYear(nextYear);
        return nextYear;
      });
    }, 1700);
    return () => window.clearInterval(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [playing, timeline]);

  const {
    primaryNodes,
    secondaryNodes,
    visibleFlows,
    topCorridors,
    selectedDossier,
    displayedTotal,
  } = useMemo(() => {
    const originMap = new Map<
      string,
      { iso3: string; name: string; coords: [number, number]; total: number }
    >();
    const asylumMap = new Map<
      string,
      { iso3: string; name: string; coords: [number, number]; total: number }
    >();

    let totalVol = 0;
    for (const f of activeFlows) {
      totalVol += f.value;
      const o = originMap.get(f.from_iso3);
      originMap.set(f.from_iso3, {
        iso3: f.from_iso3,
        name: f.from_name,
        coords: f.from_coords,
        total: (o?.total ?? 0) + f.value,
      });

      const a = asylumMap.get(f.to_iso3);
      asylumMap.set(f.to_iso3, {
        iso3: f.to_iso3,
        name: f.to_name,
        coords: f.to_coords,
        total: (a?.total ?? 0) + f.value,
      });
    }

    const activeMap = perspective === 'origin' ? originMap : asylumMap;
    const counterpartMap = perspective === 'origin' ? asylumMap : originMap;
    const sortedAll = [...activeFlows].sort((a, b) => b.value - a.value);

    const focusedFlows = selectedIso
      ? sortedAll.filter((f) =>
          perspective === 'origin' ? f.from_iso3 === selectedIso : f.to_iso3 === selectedIso,
        )
      : sortedAll.slice(0, 42);

    const connectedCounterparts = new Set<string>();
    for (const f of focusedFlows) {
      connectedCounterparts.add(perspective === 'origin' ? f.to_iso3 : f.from_iso3);
    }

    const selectedNode = selectedIso ? activeMap.get(selectedIso) ?? null : null;
    const dossier =
      selectedNode && focusedFlows.length > 0
        ? {
            iso3: selectedNode.iso3,
            name: selectedNode.name,
            total: selectedNode.total,
            partners: focusedFlows.slice(0, 12).map((f) => ({
              iso3: perspective === 'origin' ? f.to_iso3 : f.from_iso3,
              name: perspective === 'origin' ? f.to_name : f.from_name,
              value: f.value,
            })),
          }
        : null;

    return {
      primaryNodes: Array.from(activeMap.values()).sort((a, b) => b.total - a.total),
      secondaryNodes: selectedIso
        ? Array.from(counterpartMap.values()).filter((n) => connectedCounterparts.has(n.iso3))
        : [],
      visibleFlows: focusedFlows,
      topCorridors: sortedAll.slice(0, 5),
      selectedDossier: dossier,
      displayedTotal: totalVol,
    };
  }, [activeFlows, perspective, selectedIso]);

  const activeRegion = useMemo(
    () => REGION_VIEWS.find((r) => r.id === regionId) ?? REGION_VIEWS[0],
    [regionId],
  );

  const option = useMemo<echarts.EChartsCoreOption>(() => {
    const isFocused = Boolean(selectedIso);
    const ringColor = perspective === 'origin' ? RED_ORIGIN : BLUE_ASYLUM;
    const ringFill = perspective === 'origin' ? RED_SOFT : BLUE_SOFT;
    const partnerColor = perspective === 'origin' ? BLUE_ASYLUM : RED_ORIGIN;
    const partnerFill = perspective === 'origin' ? BLUE_SOFT : RED_SOFT;

    // Layer 1: Atmospheric outer halo ribbons for major corridors (gives bioluminescent depth)
    const haloLines = visibleFlows.slice(0, 22).map((f, idx) => {
      const coreW = flowWidthForPeople(f.value, isFocused);
      const curve = corridorCurveness(f.from_iso3, f.to_iso3, idx);
      return {
        coords: [f.from_coords, f.to_coords],
        lineStyle: {
          width: coreW * 2.5,
          opacity: isFocused ? 0.16 : 0.11,
          curveness: curve,
          color: makeDirectionalGradient(f.from_coords, f.to_coords),
        },
      };
    });

    // Layer 2: Crisp core proportional flow ribbons (Red Origin -> Violet -> Cyan Asylum)
    const coreLines = visibleFlows.map((f, idx) => {
      const coreW = flowWidthForPeople(f.value, isFocused);
      const curve = corridorCurveness(f.from_iso3, f.to_iso3, idx);
      return {
        fromName: f.from_name,
        toName: f.to_name,
        fromIso: f.from_iso3,
        toIso: f.to_iso3,
        coords: [f.from_coords, f.to_coords],
        value: f.value,
        sharePct: displayedTotal > 0 ? (f.value / displayedTotal) * 100 : 0,
        lineStyle: {
          width: coreW,
          opacity: flowOpacityForPeople(f.value, isFocused),
          curveness: curve,
          cap: 'round',
          color: makeDirectionalGradient(f.from_coords, f.to_coords),
        },
      };
    });

    // Layer 3: Living directional flow streams (animated arrow-comets moving Origin -> Asylum)
    const streamCount = isFocused ? Math.min(visibleFlows.length, 24) : Math.min(visibleFlows.length, 18);
    const streamLines = animateStreams
      ? visibleFlows.slice(0, streamCount).map((f, idx) => {
          const curve = corridorCurveness(f.from_iso3, f.to_iso3, idx);
          const norm = Math.min(1, Math.sqrt(f.value / FLOW_REF_PEOPLE));
          return {
            coords: [f.from_coords, f.to_coords],
            lineStyle: { width: 0, opacity: 0, curveness: curve },
            effect: {
              symbolSize: Math.max(4, Math.min(9.5, 3.8 + norm * 5.8)),
            },
          };
        })
      : [];

    // Concentric editorial rings (outer proportional ring + delicate inner ring for major crises)
    const primaryRings = primaryNodes.map((n, idx) => {
      const isSelected = selectedIso === n.iso3;
      const dimmed = isFocused && !isSelected;
      const size = ringDiameterForPeople(n.total);
      return {
        name: n.name,
        iso3: n.iso3,
        role: perspective,
        value: [n.coords[0], n.coords[1], n.total],
        symbolSize: size,
        itemStyle: {
          color: isSelected ? ringFill : dimmed ? 'transparent' : ringFill,
          borderColor: ringColor,
          borderWidth: isSelected ? 2.6 : 1.7,
          opacity: dimmed ? 0.16 : 0.96,
          shadowBlur: isSelected ? 22 : 9,
          shadowColor: ringColor,
        },
        label: {
          show: isSelected || (!isFocused && idx < 9),
          position: 'right',
          distance: 7,
          formatter: (p: { name: string }) => p.name.replace(/\s*\(.*?\)/g, ''),
          color: isSelected ? '#ffffff' : '#dbe4f0',
          fontSize: isSelected ? 11.5 : 10,
          fontWeight: isSelected ? 700 : 500,
          textBorderColor: '#070a10',
          textBorderWidth: 3,
        },
      };
    });

    const innerEchoRings = primaryNodes
      .filter((n) => n.total >= 450_000)
      .map((n) => {
        const isSelected = selectedIso === n.iso3;
        const dimmed = isFocused && !isSelected;
        return {
          value: [n.coords[0], n.coords[1], n.total],
          symbolSize: ringDiameterForPeople(n.total) * 0.56,
          itemStyle: {
            color: 'transparent',
            borderColor: ringColor,
            borderWidth: 0.9,
            borderType: 'dashed',
            opacity: dimmed ? 0.08 : isSelected ? 0.65 : 0.35,
          },
        };
      });

    const centerPins = primaryNodes.map((n) => {
      const dimmed = isFocused && selectedIso !== n.iso3;
      return {
        name: n.name,
        iso3: n.iso3,
        value: [n.coords[0], n.coords[1], n.total],
        symbolSize: selectedIso === n.iso3 ? 6 : 3.2,
        itemStyle: {
          color: '#ffffff',
          borderColor: ringColor,
          borderWidth: 1.5,
          opacity: dimmed ? 0.2 : 0.95,
        },
      };
    });

    // Connected partner rings sized by the exact corridor headcount on the same people scale
    const partnerFlowTotals = new Map<string, number>();
    for (const f of visibleFlows) {
      const key = perspective === 'origin' ? f.to_iso3 : f.from_iso3;
      partnerFlowTotals.set(key, (partnerFlowTotals.get(key) ?? 0) + f.value);
    }
    const partnerRings = secondaryNodes.map((n, idx) => {
      const corridorVol = partnerFlowTotals.get(n.iso3) ?? n.total;
      const size = ringDiameterForPeople(corridorVol);
      return {
        name: n.name,
        iso3: n.iso3,
        role: perspective === 'origin' ? 'asylum' : 'origin',
        value: [n.coords[0], n.coords[1], corridorVol],
        symbolSize: size,
        itemStyle: {
          color: partnerFill,
          borderColor: partnerColor,
          borderWidth: 1.8,
          opacity: 0.96,
          shadowBlur: 12,
          shadowColor: partnerColor,
        },
        label: {
          show: idx < 11,
          position: 'right',
          distance: 6,
          formatter: (p: { name: string }) => p.name.replace(/\s*\(.*?\)/g, ''),
          color: '#f1f5f9',
          fontSize: 10,
          textBorderColor: '#070a10',
          textBorderWidth: 3,
        },
      };
    });

    return {
      backgroundColor: 'transparent',
      tooltip: {
        trigger: 'item',
        backgroundColor: 'rgba(8, 11, 18, 0.96)',
        borderColor: '#2a3346',
        borderWidth: 1,
        padding: [10, 12],
        textStyle: { color: '#f8fafc', fontSize: 12 },
        formatter: (params: Record<string, unknown>) => {
          if (params.seriesName === 'Core Flows') {
            const d = params.data as {
              fromName: string;
              toName: string;
              value: number;
              sharePct: number;
            };
            const barW = Math.max(8, Math.min(100, (d.value / FLOW_REF_PEOPLE) * 100));
            return `<div style="font-size:10px;letter-spacing:0.1em;color:#94a3b8;text-transform:uppercase;margin-bottom:4px">Refugee Flow Corridor</div>
                    <div style="font-weight:600;font-size:13px;margin-bottom:4px">
                      <span style="color:${RED_ORIGIN}">${d.fromName}</span>
                      <span style="color:#64748b"> → </span>
                      <span style="color:${BLUE_ASYLUM}">${d.toName}</span>
                    </div>
                    <div style="display:flex;justify-content:space-between;gap:14px;font-family:monospace;font-size:12px">
                      <span style="color:#ffffff;font-weight:700">${formatNumber(d.value)} people</span>
                      <span style="color:#94a3b8">${d.sharePct.toFixed(1)}% of mapped</span>
                    </div>
                    <div style="margin-top:6px;height:4px;width:100%;background:#1e293b;border-radius:99px;overflow:hidden">
                      <div style="height:100%;width:${barW}%;background:linear-gradient(90deg,${RED_ORIGIN},${VIOLET_MID},${BLUE_ASYLUM})"></div>
                    </div>`;
          }
          const d = params.data as {
            name?: string;
            value?: [number, number, number];
            role?: string;
          };
          if (d?.value) {
            const isOrig = d.role === 'origin';
            const badgeColor = isOrig ? RED_ORIGIN : BLUE_ASYLUM;
            const roleText = isOrig ? 'COUNTRY OF ORIGIN' : 'COUNTRY OF ASYLUM';
            return `<div style="font-size:10px;letter-spacing:0.1em;color:${badgeColor};font-weight:700">${roleText}</div>
                    <div style="font-weight:600;font-size:13px;margin:2px 0">${d.name}</div>
                    <div style="color:#e2e8f0;font-family:monospace;font-weight:600">${formatNumber(d.value[2])} people</div>
                    <div style="color:#64748b;font-size:10px;margin-top:4px">Click ring to isolate radiating corridors</div>`;
          }
          return '';
        },
      },
      geo: {
        map: 'world',
        roam: true,
        zoom: activeRegion.zoom,
        center: activeRegion.center,
        scaleLimit: { min: 1.0, max: 9 },
        itemStyle: {
          areaColor: '#161c28',
          borderColor: '#253045',
          borderWidth: 0.65,
          shadowColor: 'rgba(0, 0, 0, 0.55)',
          shadowBlur: 12,
        },
        emphasis: {
          itemStyle: {
            areaColor: '#1f2838',
            borderColor: '#384866',
          },
          label: { show: false },
        },
      },
      series: [
        {
          name: 'Flow Glow',
          type: 'lines',
          coordinateSystem: 'geo',
          zlevel: 1,
          silent: true,
          data: haloLines,
        },
        {
          name: 'Core Flows',
          type: 'lines',
          coordinateSystem: 'geo',
          zlevel: 2,
          emphasis: {
            lineStyle: {
              opacity: 1,
              shadowBlur: 14,
              shadowColor: '#ffffff',
            },
          },
          data: coreLines,
        },
        {
          name: 'Living Streams',
          type: 'lines',
          coordinateSystem: 'geo',
          zlevel: 3,
          silent: true,
          effect: {
            show: animateStreams,
            constantSpeed: isFocused ? 46 : 34,
            trailLength: 0.42,
            symbol: 'arrow',
            symbolSize: 5.5,
            color: '#f8fafc',
          },
          data: streamLines,
        },
        {
          name: 'Inner Echo Rings',
          type: 'scatter',
          coordinateSystem: 'geo',
          zlevel: 4,
          symbol: 'circle',
          silent: true,
          data: innerEchoRings,
        },
        {
          name: 'Country Rings',
          type: 'scatter',
          coordinateSystem: 'geo',
          zlevel: 5,
          symbol: 'circle',
          cursor: 'pointer',
          data: primaryRings,
        },
        {
          name: 'Center Pins',
          type: 'scatter',
          coordinateSystem: 'geo',
          zlevel: 6,
          symbol: 'circle',
          silent: true,
          data: centerPins,
        },
        {
          name: 'Connected Countries',
          type: 'scatter',
          coordinateSystem: 'geo',
          zlevel: 6,
          symbol: 'circle',
          cursor: 'pointer',
          data: partnerRings,
        },
      ],
    };
  }, [
    primaryNodes,
    secondaryNodes,
    visibleFlows,
    perspective,
    selectedIso,
    activeRegion,
    animateStreams,
    displayedTotal,
  ]);

  function handleChartClick(params: Record<string, unknown>) {
    if (params.seriesName === 'Core Flows') {
      const d = params.data as { fromIso?: string; toIso?: string } | undefined;
      if (d?.fromIso && perspective === 'origin') {
        setSelectedIso(d.fromIso);
        return;
      }
      if (d?.toIso && perspective === 'asylum') {
        setSelectedIso(d.toIso);
        return;
      }
    }
    const data = params.data as { iso3?: string; role?: MapPerspective } | undefined;
    if (!data?.iso3) return;
    if (data.role && data.role !== perspective) {
      setPerspective(data.role);
      setSelectedIso(data.iso3);
      return;
    }
    setSelectedIso((curr) => (curr === data.iso3 ? null : data.iso3!));
  }

  const maxTimelineVal = Math.max(...timeline.map((t) => t.total), 1);

  return (
    <div
      className={`relative overflow-hidden rounded-xl border border-slate-800/90 shadow-2xl ${
        expanded ? 'fixed inset-4 z-50 flex flex-col' : ''
      }`}
      style={{
        background:
          'radial-gradient(ellipse at 50% 42%, #0e1525 0%, #070a11 68%, #04060b 100%)',
      }}
    >
      {/* Top-Left Refugee Project Editorial HUD */}
      <div className="pointer-events-none absolute left-4 top-3.5 z-10 flex flex-col gap-2">
        <div className="pointer-events-auto flex items-baseline gap-3">
          <span className="font-mono text-3xl font-light tracking-tight text-white tabular-nums drop-shadow">
            {activeYear}
          </span>
          <div className="flex flex-col">
            <span className="text-[10px] font-medium uppercase tracking-[0.15em] text-slate-400">
              {selectedDossier
                ? selectedDossier.name
                : perspective === 'origin'
                  ? 'Global Origin Flows'
                  : 'Global Asylum Flows'}
            </span>
            <span className="font-mono text-xs font-semibold text-slate-100 tabular-nums">
              {formatCompact(selectedDossier ? selectedDossier.total : displayedTotal, 'people')}{' '}
              <span className="font-sans font-normal text-slate-500">
                across {visibleFlows.length} corridors
              </span>
            </span>
          </div>
          {yearLoading && <Loader2 className="h-3.5 w-3.5 animate-spin text-sky-400" />}
        </div>

        {/* Dual Mode Toggle + Controls */}
        <div className="pointer-events-auto flex flex-wrap items-center gap-1.5">
          <div className="inline-flex rounded-full border border-slate-700/80 bg-[#0b101b]/90 p-0.5 backdrop-blur">
            <button
              onClick={() => {
                setPerspective('origin');
                setSelectedIso(null);
              }}
              className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wider transition ${
                perspective === 'origin'
                  ? 'bg-[#ff3b5c]/20 text-[#ff6b81] ring-1 ring-[#ff3b5c]/50'
                  : 'text-slate-400 hover:text-slate-200'
              }`}
            >
              <span className="h-2 w-2 rounded-full border border-[#ff3b5c] bg-[#ff3b5c]/30" />
              Origin
            </button>
            <button
              onClick={() => {
                setPerspective('asylum');
                setSelectedIso(null);
              }}
              className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wider transition ${
                perspective === 'asylum'
                  ? 'bg-[#00d4ff]/20 text-[#38bdf8] ring-1 ring-[#00d4ff]/50'
                  : 'text-slate-400 hover:text-slate-200'
              }`}
            >
              <span className="h-2 w-2 rounded-full border border-[#00d4ff] bg-[#00d4ff]/30" />
              Asylum
            </button>
          </div>

          <button
            onClick={() => setAnimateStreams((v) => !v)}
            className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-[10px] font-medium backdrop-blur transition ${
              animateStreams
                ? 'border-sky-500/40 bg-sky-500/15 text-sky-200'
                : 'border-slate-800 bg-[#0b101b]/80 text-slate-400 hover:text-slate-200'
            }`}
          >
            <Sparkles className="h-2.5 w-2.5" />
            {animateStreams ? 'Flow Motion: On' : 'Flow Motion: Off'}
          </button>

          {selectedIso && (
            <button
              onClick={() => setSelectedIso(null)}
              className="inline-flex items-center gap-1 rounded-full border border-slate-600 bg-[#0b101b]/95 px-2.5 py-1 text-[10px] font-medium text-white hover:border-sky-400"
            >
              <X className="h-3 w-3" /> Reset Focus
            </button>
          )}
        </div>
      </div>

      {/* Top-Right Region Camera Presets & Fullscreen Toggle */}
      {!selectedDossier && (
        <div className="absolute right-3 top-3.5 z-10 flex items-center gap-1.5">
          <div className="hidden sm:inline-flex items-center rounded-full border border-slate-800/90 bg-[#0b101b]/85 p-0.5 backdrop-blur">
            {REGION_VIEWS.map((r) => (
              <button
                key={r.id}
                onClick={() => setRegionId(r.id)}
                className={`rounded-full px-2 py-0.5 text-[10px] font-medium transition ${
                  regionId === r.id
                    ? 'bg-slate-700/80 text-white'
                    : 'text-slate-400 hover:text-slate-200'
                }`}
              >
                {r.label}
              </button>
            ))}
          </div>
          <button
            onClick={() => setExpanded((e) => !e)}
            title={expanded ? 'Exit theater view' : 'Expand map'}
            className="flex h-7 w-7 items-center justify-center rounded-full border border-slate-800 bg-[#0b101b]/90 text-slate-300 backdrop-blur transition hover:border-sky-400 hover:text-white"
          >
            {expanded ? <Minimize2 className="h-3.5 w-3.5" /> : <Maximize2 className="h-3.5 w-3.5" />}
          </button>
        </div>
      )}

      {/* Right Floating Country Dossier Drawer (on ring click) */}
      {selectedDossier && (
        <aside className="absolute right-3 top-3 z-10 w-68 rounded-xl border border-slate-700/80 bg-[#090d16]/92 p-3.5 shadow-2xl backdrop-blur-md">
          <div className="flex items-start justify-between gap-2">
            <div>
              <div
                className="text-[9px] font-bold uppercase tracking-[0.15em]"
                style={{ color: perspective === 'origin' ? RED_ORIGIN : BLUE_ASYLUM }}
              >
                {perspective === 'origin' ? 'Fleeing From' : 'Hosted In'} · {activeYear}
              </div>
              <h4 className="mt-0.5 text-sm font-semibold text-white">{selectedDossier.name}</h4>
              <div className="font-mono text-xs font-semibold text-slate-200 tabular-nums">
                {formatNumber(selectedDossier.total)} people
              </div>
            </div>
            <button
              onClick={() => setSelectedIso(null)}
              className="rounded-md p-1 text-slate-400 hover:bg-slate-800 hover:text-white"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>

          <div className="mt-3 border-t border-slate-800/90 pt-2.5">
            <div className="mb-2 text-[10px] font-medium uppercase tracking-wider text-slate-400">
              {perspective === 'origin' ? 'Top Asylum Destinations' : 'Top Origin Countries'}
            </div>
            <div className="max-h-60 space-y-2 overflow-y-auto pr-1">
              {selectedDossier.partners.map((p) => {
                const pct = Math.min(100, (p.value / selectedDossier.total) * 100);
                return (
                  <div key={p.iso3} className="space-y-0.5">
                    <div className="flex items-center justify-between text-[11px]">
                      <span className="truncate text-slate-200 pr-2">{p.name}</span>
                      <span className="font-mono text-[10px] text-slate-300 tabular-nums">
                        {formatCompact(p.value, 'people')}{' '}
                        <span className="text-slate-500">({pct.toFixed(0)}%)</span>
                      </span>
                    </div>
                    <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-800/90">
                      <div
                        className="h-full rounded-full"
                        style={{
                          width: `${Math.max(4, pct)}%`,
                          background: `linear-gradient(90deg, ${RED_ORIGIN}, ${VIOLET_MID}, ${BLUE_ASYLUM})`,
                        }}
                      />
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        </aside>
      )}

      {/* Main Glowing World Canvas */}
      <div className={expanded ? 'flex-1 min-h-0' : ''}>
        <EChartBox
          option={option}
          height={expanded ? 640 : 500}
          onChartClick={handleChartClick}
        />
      </div>

      {/* Largest Corridors Quick-Inspect Strip */}
      {topCorridors.length > 0 && (
        <div className="flex items-center gap-1.5 overflow-x-auto border-t border-slate-800/60 bg-[#080c14]/90 px-4 py-2">
          <span className="shrink-0 text-[9px] font-semibold uppercase tracking-[0.14em] text-slate-500 mr-1">
            Largest Flows
          </span>
          {topCorridors.map((c) => {
            const targetIso = perspective === 'origin' ? c.from_iso3 : c.to_iso3;
            const active = selectedIso === targetIso;
            return (
              <button
                key={`${c.from_iso3}-${c.to_iso3}`}
                onClick={() => setSelectedIso((curr) => (curr === targetIso ? null : targetIso))}
                className={`inline-flex shrink-0 items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[10px] transition ${
                  active
                    ? 'border-sky-400/70 bg-sky-500/15 text-white'
                    : 'border-slate-800 bg-slate-900/70 text-slate-300 hover:border-slate-600 hover:text-white'
                }`}
              >
                <span className="font-semibold text-[#ff6b81]">{c.from_iso3}</span>
                <ArrowRight className="h-2.5 w-2.5 text-slate-500" />
                <span className="font-semibold text-[#38bdf8]">{c.to_iso3}</span>
                <span className="font-mono text-[10px] text-slate-400">
                  {formatCompact(c.value, 'people')}
                </span>
              </button>
            );
          })}
        </div>
      )}

      {/* Bottom Interactive Chronological Bar-Chart Timeline */}
      {enableTimeline && timeline.length > 0 && (
        <div className="border-t border-slate-800/80 bg-[#090d15] px-4 py-2.5">
          <div className="flex items-end gap-3">
            <button
              onClick={() => setPlaying((p) => !p)}
              title={playing ? 'Pause timeline' : 'Animate across years'}
              className="mb-1 flex h-7 w-7 shrink-0 items-center justify-center rounded-full border border-slate-700 bg-slate-900 text-slate-200 transition hover:border-sky-400 hover:text-white"
            >
              {playing ? <Pause className="h-3 w-3" /> : <Play className="h-3 w-3 ml-0.5" />}
            </button>

            <div className="flex flex-1 items-end gap-1 h-12">
              {timeline.map((pt) => {
                const isCurrent = pt.year === activeYear;
                const hPct = Math.max(12, Math.round((pt.total / maxTimelineVal) * 100));
                const activeColor = perspective === 'origin' ? RED_ORIGIN : BLUE_ASYLUM;
                return (
                  <button
                    key={pt.year}
                    onClick={() => {
                      setPlaying(false);
                      void selectYear(pt.year);
                    }}
                    title={`${pt.year}: ${formatCompact(pt.total, 'people')} displaced`}
                    className="group flex flex-1 flex-col items-center justify-end h-full focus:outline-none"
                  >
                    <div className="flex w-full flex-1 items-end">
                      <div
                        className="w-full rounded-t-[2px] transition-all duration-200"
                        style={{
                          height: `${hPct}%`,
                          background: isCurrent
                            ? `linear-gradient(180deg, ${activeColor}, ${VIOLET_MID})`
                            : '#242e42',
                          opacity: isCurrent ? 1 : 0.78,
                        }}
                      />
                    </div>
                    <span
                      className={`mt-1 font-mono text-[9px] tabular-nums transition ${
                        isCurrent
                          ? 'font-bold text-white'
                          : 'text-slate-500 group-hover:text-slate-300'
                      }`}
                    >
                      {String(pt.year).slice(-2)}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        </div>
      )}

      {/* Minimal Cartographic Scale & Legend Bar */}
      <div className="flex flex-wrap items-center gap-4 border-t border-slate-900 bg-[#06080e] px-4 py-2 text-[10px] text-slate-400">
        <span className="inline-flex items-center gap-1.5">
          <span className="h-2.5 w-2.5 rounded-full border-[1.5px] border-[#ff3b5c] bg-[#ff3b5c]/20" />
          Origin
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="h-2.5 w-2.5 rounded-full border-[1.5px] border-[#00d4ff] bg-[#00d4ff]/20" />
          Asylum
        </span>
        <span className="inline-flex items-center gap-2 border-l border-slate-800 pl-3">
          <span className="text-slate-500">Flow ribbon width:</span>
          <span className="inline-flex items-center gap-1">
            <span
              className="w-4 rounded-full"
              style={{
                height: '1.5px',
                background: `linear-gradient(90deg, ${RED_ORIGIN}, ${VIOLET_MID}, ${BLUE_ASYLUM})`,
              }}
            />
            100K
          </span>
          <span className="inline-flex items-center gap-1">
            <span
              className="w-4 rounded-full"
              style={{
                height: '4.5px',
                background: `linear-gradient(90deg, ${RED_ORIGIN}, ${VIOLET_MID}, ${BLUE_ASYLUM})`,
              }}
            />
            1M
          </span>
          <span className="inline-flex items-center gap-1">
            <span
              className="w-4 rounded-full"
              style={{
                height: '9px',
                background: `linear-gradient(90deg, ${RED_ORIGIN}, ${VIOLET_MID}, ${BLUE_ASYLUM})`,
              }}
            />
            3M+
          </span>
        </span>
        <span className="ml-auto text-slate-500">
          Animated arrows show direction (Origin → Asylum) · Click any ring or flow to focus
        </span>
      </div>
    </div>
  );
}

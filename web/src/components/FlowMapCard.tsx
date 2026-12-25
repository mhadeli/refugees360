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

type Coord = [number, number];
type Ring = Coord[];
type PolygonCoords = Ring[];

function clipRingAtLon(ring: Ring, xBound: number, keepLess: boolean): Ring | null {
  const inside = (x: number) => (keepLess ? x <= xBound : x >= xBound);
  const out: Coord[] = [];
  for (let i = 0; i < ring.length - 1; i++) {
    const [x1, y1] = ring[i];
    const [x2, y2] = ring[i + 1];
    const in1 = inside(x1);
    const in2 = inside(x2);
    if (in1) out.push([x1, y1]);
    if (in1 !== in2 && x2 !== x1) {
      const t = (xBound - x1) / (x2 - x1);
      out.push([xBound, y1 + t * (y2 - y1)]);
    }
  }
  if (out.length < 3) return null;
  out.push(out[0]);
  return out;
}

function splitAntimeridianRing(ring: Ring): Ring[] {
  let hasJump = false;
  for (let i = 1; i < ring.length; i++) {
    if (Math.abs(ring[i][0] - ring[i - 1][0]) > 180) {
      hasJump = true;
      break;
    }
  }
  if (!hasJump) return [ring];

  // Unwrap longitudes continuously so consecutive vertices never jump across ±180°
  const unwrapped: Ring = [ring[0]];
  for (let i = 1; i < ring.length; i++) {
    let [x, y] = ring[i];
    const prevX = unwrapped[i - 1][0];
    while (x - prevX > 180) x -= 360;
    while (x - prevX < -180) x += 360;
    unwrapped.push([x, y]);
  }

  let minX = Infinity;
  let maxX = -Infinity;
  for (const [x] of unwrapped) {
    if (x < minX) minX = x;
    if (x > maxX) maxX = x;
  }

  const pieces: Ring[] = [];
  if (maxX > 180) {
    const east = clipRingAtLon(unwrapped, 180, true);
    const west = clipRingAtLon(unwrapped, 180, false);
    if (east) pieces.push(east);
    if (west) pieces.push(west.map(([x, y]) => [x - 360, y]));
  } else if (minX < -180) {
    const west = clipRingAtLon(unwrapped, -180, false);
    const east = clipRingAtLon(unwrapped, -180, true);
    if (west) pieces.push(west);
    if (east) pieces.push(east.map(([x, y]) => [x + 360, y]));
  } else {
    pieces.push(unwrapped);
  }
  return pieces;
}

function fixWorldAntimeridian(geoJson: {
  type: string;
  features: Array<{
    id?: string | number;
    properties?: Record<string, unknown>;
    geometry: {
      type: string;
      coordinates: PolygonCoords | PolygonCoords[];
    };
  }>;
}) {
  return {
    ...geoJson,
    features: geoJson.features
      // Exclude Antarctica (ISO numeric 010) for balanced world framing
      .filter((f) => String(f.id) !== '010')
      .map((f) => {
        const polys: PolygonCoords[] =
          f.geometry.type === 'Polygon'
            ? [f.geometry.coordinates as PolygonCoords]
            : (f.geometry.coordinates as PolygonCoords[]);

        let changed = false;
        const fixedPolys: PolygonCoords[] = [];
        for (const poly of polys) {
          const outer = poly[0];
          const splitOuter = splitAntimeridianRing(outer);
          if (splitOuter.length === 1 && splitOuter[0] === outer) {
            fixedPolys.push(poly);
          } else {
            changed = true;
            for (const piece of splitOuter) {
              fixedPolys.push([piece]);
            }
          }
        }

        if (!changed) return f;
        return {
          ...f,
          geometry: {
            type: 'MultiPolygon',
            coordinates: fixedPolys,
          },
        };
      }),
  };
}

function ensureWorldMapRegistered() {
  if (worldRegistered) return;
  const topology = worldAtlas as unknown as Parameters<typeof feature>[0] & {
    objects: { countries: Parameters<typeof feature>[1] };
  };
  const rawGeo = feature(topology, topology.objects.countries) as unknown as Parameters<
    typeof fixWorldAntimeridian
  >[0];
  const cleanGeo = fixWorldAntimeridian(rawGeo);
  echarts.registerMap('world', cleanGeo as unknown as Parameters<typeof echarts.registerMap>[1]);
  worldRegistered = true;
}

type MapPerspective = 'origin' | 'asylum';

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

function flowOpacityForPeople(people: number, focused: boolean, isDark: boolean): number {
  const norm = Math.min(1, Math.sqrt(Math.max(people, 0) / FLOW_REF_PEOPLE));
  if (isDark) {
    return focused ? 0.5 + norm * 0.48 : 0.28 + norm * 0.6;
  }
  return focused ? 0.58 + norm * 0.38 : 0.34 + norm * 0.56;
}

/** Deterministic subtle curvature variation so nearby corridors fan gracefully without colliding. */
function corridorCurveness(fromIso: string, toIso: string, idx: number): number {
  const hash = (fromIso.charCodeAt(0) * 17 + toIso.charCodeAt(0) * 31 + idx * 7) % 11;
  return 0.16 + hash * 0.018;
}

interface FlowMapCardProps {
  flows: FlowArc[];
  period?: string;
  enableTimeline?: boolean;
  theme?: 'dark' | 'light';
}

export function FlowMapCard({
  flows: initialFlows,
  period,
  enableTimeline = true,
  theme = 'dark',
}: FlowMapCardProps) {
  ensureWorldMapRegistered();

  const isDark = theme === 'dark';

  // High-contrast palette tuned for crisp legibility in both Night and Light modes
  const palette = useMemo(
    () =>
      isDark
        ? {
            red: '#ff4265',
            redSoft: 'rgba(255, 66, 101, 0.16)',
            violet: '#a855f7',
            blue: '#00d4ff',
            blueSoft: 'rgba(0, 212, 255, 0.16)',
            canvasBg:
              'radial-gradient(ellipse at 50% 42%, #16233b 0%, #0f192c 62%, #0a1120 100%)',
            landArea: '#2b3b54',
            landBorder: '#536b8d',
            landHover: '#364b6a',
            landHoverBorder: '#7c96ba',
            landShadow: 'rgba(2, 6, 16, 0.5)',
            labelColor: '#f1f5f9',
            labelHalo: '#0c1526',
            particleColor: '#ffffff',
            tooltipBg: 'rgba(15, 23, 42, 0.96)',
            tooltipBorder: '#334155',
            tooltipText: '#f8fafc',
            tooltipMuted: '#94a3b8',
            barBg: '#1e293b',
            timelineIdle: '#334155',
          }
        : {
            red: '#e11d48',
            redSoft: 'rgba(225, 29, 72, 0.14)',
            violet: '#7c3aed',
            blue: '#0284c7',
            blueSoft: 'rgba(2, 132, 199, 0.14)',
            canvasBg:
              'radial-gradient(ellipse at 50% 42%, #e9f2fa 0%, #dce9f5 65%, #d0e1f0 100%)',
            landArea: '#ffffff',
            landBorder: '#94a3b8',
            landHover: '#f1f5f9',
            landHoverBorder: '#475569',
            landShadow: 'rgba(15, 23, 42, 0.10)',
            labelColor: '#0f172a',
            labelHalo: '#ffffff',
            particleColor: '#0f172a',
            tooltipBg: 'rgba(255, 255, 255, 0.97)',
            tooltipBorder: '#cbd5e1',
            tooltipText: '#0f172a',
            tooltipMuted: '#64748b',
            barBg: '#e2e8f0',
            timelineIdle: '#cbd5e1',
          },
    [isDark],
  );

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
    const ringColor = perspective === 'origin' ? palette.red : palette.blue;
    const ringFill = perspective === 'origin' ? palette.redSoft : palette.blueSoft;
    const partnerColor = perspective === 'origin' ? palette.blue : palette.red;
    const partnerFill = perspective === 'origin' ? palette.blueSoft : palette.redSoft;

    const makeGrad = (from: [number, number], to: [number, number]) => {
      const dx = to[0] - from[0];
      const dy = to[1] - from[1];
      const x0 = dx >= 0 ? 0 : 1;
      const x1 = dx >= 0 ? 1 : 0;
      const y0 = dy <= 0 ? 0 : 1;
      const y1 = dy <= 0 ? 1 : 0;
      return new echarts.graphic.LinearGradient(x0, y0, x1, y1, [
        { offset: 0, color: palette.red },
        { offset: 0.52, color: palette.violet },
        { offset: 1, color: palette.blue },
      ]);
    };

    // Layer 1: Atmospheric outer halo ribbons
    const haloLines = visibleFlows.slice(0, 22).map((f, idx) => {
      const coreW = flowWidthForPeople(f.value, isFocused);
      const curve = corridorCurveness(f.from_iso3, f.to_iso3, idx);
      return {
        coords: [f.from_coords, f.to_coords],
        lineStyle: {
          width: coreW * 2.4,
          opacity: isDark ? (isFocused ? 0.18 : 0.12) : isFocused ? 0.14 : 0.09,
          curveness: curve,
          color: makeGrad(f.from_coords, f.to_coords),
        },
      };
    });

    // Layer 2: Crisp proportional flow ribbons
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
          opacity: flowOpacityForPeople(f.value, isFocused, isDark),
          curveness: curve,
          cap: 'round',
          color: makeGrad(f.from_coords, f.to_coords),
        },
      };
    });

    // Layer 3: Animated directional arrow streams (Origin -> Asylum)
    const streamCount = isFocused
      ? Math.min(visibleFlows.length, 24)
      : Math.min(visibleFlows.length, 18);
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

    // Area-proportional hollow rings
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
          borderWidth: isSelected ? 2.6 : 1.8,
          opacity: dimmed ? 0.18 : 0.96,
          shadowBlur: isDark ? (isSelected ? 20 : 8) : isSelected ? 10 : 3,
          shadowColor: ringColor,
        },
        label: {
          show: isSelected || (!isFocused && idx < 9),
          position: 'right',
          distance: 7,
          formatter: (p: { name: string }) => p.name.replace(/\s*\(.*?\)/g, ''),
          color: palette.labelColor,
          fontSize: isSelected ? 11.5 : 10,
          fontWeight: isSelected ? 700 : 600,
          textBorderColor: palette.labelHalo,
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
            borderWidth: 0.95,
            borderType: 'dashed',
            opacity: dimmed ? 0.08 : isSelected ? 0.65 : 0.38,
          },
        };
      });

    const centerPins = primaryNodes.map((n) => {
      const dimmed = isFocused && selectedIso !== n.iso3;
      return {
        name: n.name,
        iso3: n.iso3,
        value: [n.coords[0], n.coords[1], n.total],
        symbolSize: selectedIso === n.iso3 ? 6 : 3.4,
        itemStyle: {
          color: isDark ? '#ffffff' : ringColor,
          borderColor: isDark ? ringColor : '#ffffff',
          borderWidth: 1.5,
          opacity: dimmed ? 0.2 : 0.95,
        },
      };
    });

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
          shadowBlur: isDark ? 10 : 4,
          shadowColor: partnerColor,
        },
        label: {
          show: idx < 11,
          position: 'right',
          distance: 6,
          formatter: (p: { name: string }) => p.name.replace(/\s*\(.*?\)/g, ''),
          color: palette.labelColor,
          fontSize: 10,
          fontWeight: 500,
          textBorderColor: palette.labelHalo,
          textBorderWidth: 3,
        },
      };
    });

    return {
      backgroundColor: 'transparent',
      tooltip: {
        trigger: 'item',
        backgroundColor: palette.tooltipBg,
        borderColor: palette.tooltipBorder,
        borderWidth: 1,
        padding: [10, 12],
        textStyle: { color: palette.tooltipText, fontSize: 12 },
        formatter: (params: Record<string, unknown>) => {
          if (params.seriesName === 'Core Flows') {
            const d = params.data as {
              fromName: string;
              toName: string;
              value: number;
              sharePct: number;
            };
            const barW = Math.max(8, Math.min(100, (d.value / FLOW_REF_PEOPLE) * 100));
            return `<div style="font-size:10px;letter-spacing:0.1em;color:${palette.tooltipMuted};text-transform:uppercase;margin-bottom:4px">Refugee Flow Corridor</div>
                    <div style="font-weight:600;font-size:13px;margin-bottom:4px">
                      <span style="color:${palette.red}">${d.fromName}</span>
                      <span style="color:${palette.tooltipMuted}"> → </span>
                      <span style="color:${palette.blue}">${d.toName}</span>
                    </div>
                    <div style="display:flex;justify-content:space-between;gap:14px;font-family:monospace;font-size:12px">
                      <span style="color:${palette.tooltipText};font-weight:700">${formatNumber(d.value)} people</span>
                      <span style="color:${palette.tooltipMuted}">${d.sharePct.toFixed(1)}% of mapped</span>
                    </div>
                    <div style="margin-top:6px;height:4px;width:100%;background:${palette.barBg};border-radius:99px;overflow:hidden">
                      <div style="height:100%;width:${barW}%;background:linear-gradient(90deg,${palette.red},${palette.violet},${palette.blue})"></div>
                    </div>`;
          }
          const d = params.data as {
            name?: string;
            value?: [number, number, number];
            role?: string;
          };
          if (d?.value) {
            const isOrig = d.role === 'origin';
            const badgeColor = isOrig ? palette.red : palette.blue;
            const roleText = isOrig ? 'COUNTRY OF ORIGIN' : 'COUNTRY OF ASYLUM';
            return `<div style="font-size:10px;letter-spacing:0.1em;color:${badgeColor};font-weight:700">${roleText}</div>
                    <div style="font-weight:600;font-size:13px;margin:2px 0;color:${palette.tooltipText}">${d.name}</div>
                    <div style="color:${palette.tooltipText};font-family:monospace;font-weight:600">${formatNumber(d.value[2])} people</div>
                    <div style="color:${palette.tooltipMuted};font-size:10px;margin-top:4px">Click ring to isolate radiating corridors</div>`;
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
          areaColor: palette.landArea,
          borderColor: palette.landBorder,
          borderWidth: 0.85,
          shadowColor: palette.landShadow,
          shadowBlur: isDark ? 10 : 6,
        },
        emphasis: {
          itemStyle: {
            areaColor: palette.landHover,
            borderColor: palette.landHoverBorder,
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
              shadowBlur: 12,
              shadowColor: isDark ? '#ffffff' : palette.violet,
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
            color: palette.particleColor,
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
    palette,
    isDark,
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
      className={`relative overflow-hidden rounded-xl border border-slate-300 shadow-xl dark:border-slate-700/80 ${
        expanded ? 'fixed inset-4 z-50 flex flex-col' : ''
      }`}
      style={{ background: palette.canvasBg }}
    >
      {/* Top-Left Editorial HUD */}
      <div className="pointer-events-none absolute left-4 top-3.5 z-10 flex flex-col gap-2">
        <div className="pointer-events-auto flex items-baseline gap-3 rounded-xl bg-white/75 px-3 py-1.5 backdrop-blur-md dark:bg-slate-950/65">
          <span className="font-mono text-3xl font-light tracking-tight text-slate-900 tabular-nums dark:text-white">
            {activeYear}
          </span>
          <div className="flex flex-col">
            <span className="text-[10px] font-semibold uppercase tracking-[0.14em] text-slate-500 dark:text-slate-300">
              {selectedDossier
                ? selectedDossier.name
                : perspective === 'origin'
                  ? 'Global Origin Flows'
                  : 'Global Asylum Flows'}
            </span>
            <span className="font-mono text-xs font-semibold text-slate-800 tabular-nums dark:text-slate-100">
              {formatCompact(selectedDossier ? selectedDossier.total : displayedTotal, 'people')}{' '}
              <span className="font-sans font-normal text-slate-500 dark:text-slate-400">
                across {visibleFlows.length} corridors
              </span>
            </span>
          </div>
          {yearLoading && <Loader2 className="h-3.5 w-3.5 animate-spin text-sky-500" />}
        </div>

        {/* Dual Mode Toggle + Controls */}
        <div className="pointer-events-auto flex flex-wrap items-center gap-1.5">
          <div className="inline-flex rounded-full border border-slate-300/90 bg-white/90 p-0.5 shadow-sm backdrop-blur dark:border-slate-700/80 dark:bg-slate-950/85">
            <button
              onClick={() => {
                setPerspective('origin');
                setSelectedIso(null);
              }}
              className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wider transition ${
                perspective === 'origin'
                  ? 'bg-rose-500/15 text-rose-700 ring-1 ring-rose-500/50 dark:bg-[#ff4265]/20 dark:text-[#ff6b81]'
                  : 'text-slate-500 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
              }`}
            >
              <span
                className="h-2 w-2 rounded-full border"
                style={{ borderColor: palette.red, backgroundColor: palette.redSoft }}
              />
              Origin
            </button>
            <button
              onClick={() => {
                setPerspective('asylum');
                setSelectedIso(null);
              }}
              className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wider transition ${
                perspective === 'asylum'
                  ? 'bg-sky-500/15 text-sky-700 ring-1 ring-sky-500/50 dark:bg-[#00d4ff]/20 dark:text-[#38bdf8]'
                  : 'text-slate-500 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
              }`}
            >
              <span
                className="h-2 w-2 rounded-full border"
                style={{ borderColor: palette.blue, backgroundColor: palette.blueSoft }}
              />
              Asylum
            </button>
          </div>

          <button
            onClick={() => setAnimateStreams((v) => !v)}
            className={`inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-[10px] font-medium shadow-sm backdrop-blur transition ${
              animateStreams
                ? 'border-sky-500/50 bg-sky-500/15 text-sky-800 dark:text-sky-200'
                : 'border-slate-300 bg-white/85 text-slate-600 hover:text-slate-900 dark:border-slate-700 dark:bg-slate-950/80 dark:text-slate-400 dark:hover:text-slate-200'
            }`}
          >
            <Sparkles className="h-2.5 w-2.5" />
            {animateStreams ? 'Flow Motion: On' : 'Flow Motion: Off'}
          </button>

          {selectedIso && (
            <button
              onClick={() => setSelectedIso(null)}
              className="inline-flex items-center gap-1 rounded-full border border-slate-400 bg-white/95 px-2.5 py-1 text-[10px] font-medium text-slate-900 shadow-sm hover:border-sky-500 dark:border-slate-600 dark:bg-slate-950/95 dark:text-white"
            >
              <X className="h-3 w-3" /> Reset Focus
            </button>
          )}
        </div>
      </div>

      {/* Top-Right Region Camera Presets & Fullscreen Toggle */}
      {!selectedDossier && (
        <div className="absolute right-3 top-3.5 z-10 flex items-center gap-1.5">
          <div className="hidden sm:inline-flex items-center rounded-full border border-slate-300/90 bg-white/90 p-0.5 shadow-sm backdrop-blur dark:border-slate-700/80 dark:bg-slate-950/85">
            {REGION_VIEWS.map((r) => (
              <button
                key={r.id}
                onClick={() => setRegionId(r.id)}
                className={`rounded-full px-2 py-0.5 text-[10px] font-medium transition ${
                  regionId === r.id
                    ? 'bg-slate-900 text-white dark:bg-slate-700 dark:text-white'
                    : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
                }`}
              >
                {r.label}
              </button>
            ))}
          </div>
          <button
            onClick={() => setExpanded((e) => !e)}
            title={expanded ? 'Exit theater view' : 'Expand map'}
            className="flex h-7 w-7 items-center justify-center rounded-full border border-slate-300 bg-white/90 text-slate-700 shadow-sm backdrop-blur transition hover:border-sky-500 hover:text-sky-600 dark:border-slate-700 dark:bg-slate-950/90 dark:text-slate-300 dark:hover:text-white"
          >
            {expanded ? <Minimize2 className="h-3.5 w-3.5" /> : <Maximize2 className="h-3.5 w-3.5" />}
          </button>
        </div>
      )}

      {/* Right Floating Country Dossier Drawer (on ring click) */}
      {selectedDossier && (
        <aside className="absolute right-3 top-3 z-10 w-68 rounded-xl border border-slate-300 bg-white/95 p-3.5 shadow-2xl backdrop-blur-md dark:border-slate-700/80 dark:bg-slate-950/92">
          <div className="flex items-start justify-between gap-2">
            <div>
              <div
                className="text-[9px] font-bold uppercase tracking-[0.15em]"
                style={{ color: perspective === 'origin' ? palette.red : palette.blue }}
              >
                {perspective === 'origin' ? 'Fleeing From' : 'Hosted In'} · {activeYear}
              </div>
              <h4 className="mt-0.5 text-sm font-semibold text-slate-900 dark:text-white">
                {selectedDossier.name}
              </h4>
              <div className="font-mono text-xs font-semibold text-slate-700 tabular-nums dark:text-slate-200">
                {formatNumber(selectedDossier.total)} people
              </div>
            </div>
            <button
              onClick={() => setSelectedIso(null)}
              className="rounded-md p-1 text-slate-500 hover:bg-slate-100 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-slate-800 dark:hover:text-white"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>

          <div className="mt-3 border-t border-slate-200 pt-2.5 dark:border-slate-800">
            <div className="mb-2 text-[10px] font-medium uppercase tracking-wider text-slate-500 dark:text-slate-400">
              {perspective === 'origin' ? 'Top Asylum Destinations' : 'Top Origin Countries'}
            </div>
            <div className="max-h-60 space-y-2 overflow-y-auto pr-1">
              {selectedDossier.partners.map((p) => {
                const pct = Math.min(100, (p.value / selectedDossier.total) * 100);
                return (
                  <div key={p.iso3} className="space-y-0.5">
                    <div className="flex items-center justify-between text-[11px]">
                      <span className="truncate text-slate-800 pr-2 dark:text-slate-200">
                        {p.name}
                      </span>
                      <span className="font-mono text-[10px] text-slate-600 tabular-nums dark:text-slate-300">
                        {formatCompact(p.value, 'people')}{' '}
                        <span className="text-slate-400 dark:text-slate-500">
                          ({pct.toFixed(0)}%)
                        </span>
                      </span>
                    </div>
                    <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-200 dark:bg-slate-800">
                      <div
                        className="h-full rounded-full"
                        style={{
                          width: `${Math.max(4, pct)}%`,
                          background: `linear-gradient(90deg, ${palette.red}, ${palette.violet}, ${palette.blue})`,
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

      {/* Main World Canvas */}
      <div className={expanded ? 'flex-1 min-h-0' : ''}>
        <EChartBox
          option={option}
          height={expanded ? 640 : 500}
          onChartClick={handleChartClick}
        />
      </div>

      {/* Largest Corridors Quick-Inspect Strip */}
      {topCorridors.length > 0 && (
        <div className="flex items-center gap-1.5 overflow-x-auto border-t border-slate-200 bg-white/90 px-4 py-2 dark:border-slate-800/80 dark:bg-slate-950/90">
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
                    ? 'border-sky-500 bg-sky-500/15 text-slate-900 dark:text-white'
                    : 'border-slate-200 bg-slate-50 text-slate-700 hover:border-slate-400 dark:border-slate-800 dark:bg-slate-900/80 dark:text-slate-300 dark:hover:border-slate-600 dark:hover:text-white'
                }`}
              >
                <span className="font-semibold" style={{ color: palette.red }}>
                  {c.from_iso3}
                </span>
                <ArrowRight className="h-2.5 w-2.5 text-slate-400" />
                <span className="font-semibold" style={{ color: palette.blue }}>
                  {c.to_iso3}
                </span>
                <span className="font-mono text-[10px] text-slate-500 dark:text-slate-400">
                  {formatCompact(c.value, 'people')}
                </span>
              </button>
            );
          })}
        </div>
      )}

      {/* Bottom Interactive Chronological Bar-Chart Timeline */}
      {enableTimeline && timeline.length > 0 && (
        <div className="border-t border-slate-200 bg-slate-50/95 px-4 py-2.5 dark:border-slate-800/80 dark:bg-slate-950/95">
          <div className="flex items-end gap-3">
            <button
              onClick={() => setPlaying((p) => !p)}
              title={playing ? 'Pause timeline' : 'Animate across years'}
              className="mb-1 flex h-7 w-7 shrink-0 items-center justify-center rounded-full border border-slate-300 bg-white text-slate-700 transition hover:border-sky-500 hover:text-sky-600 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200 dark:hover:border-sky-400 dark:hover:text-white"
            >
              {playing ? <Pause className="h-3 w-3" /> : <Play className="h-3 w-3 ml-0.5" />}
            </button>

            <div className="flex flex-1 items-end gap-1 h-12">
              {timeline.map((pt) => {
                const isCurrent = pt.year === activeYear;
                const hPct = Math.max(12, Math.round((pt.total / maxTimelineVal) * 100));
                const activeColor = perspective === 'origin' ? palette.red : palette.blue;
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
                            ? `linear-gradient(180deg, ${activeColor}, ${palette.violet})`
                            : palette.timelineIdle,
                          opacity: isCurrent ? 1 : 0.85,
                        }}
                      />
                    </div>
                    <span
                      className={`mt-1 font-mono text-[9px] tabular-nums transition ${
                        isCurrent
                          ? 'font-bold text-slate-900 dark:text-white'
                          : 'text-slate-500 group-hover:text-slate-800 dark:group-hover:text-slate-300'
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

      {/* Cartographic Scale & Legend Bar */}
      <div className="flex flex-wrap items-center gap-4 border-t border-slate-200 bg-white px-4 py-2 text-[10px] text-slate-600 dark:border-slate-900 dark:bg-slate-950 dark:text-slate-400">
        <span className="inline-flex items-center gap-1.5">
          <span
            className="h-2.5 w-2.5 rounded-full border-[1.5px]"
            style={{ borderColor: palette.red, backgroundColor: palette.redSoft }}
          />
          Origin
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span
            className="h-2.5 w-2.5 rounded-full border-[1.5px]"
            style={{ borderColor: palette.blue, backgroundColor: palette.blueSoft }}
          />
          Asylum
        </span>
        <span className="inline-flex items-center gap-2 border-l border-slate-200 pl-3 dark:border-slate-800">
          <span className="text-slate-500">Flow ribbon width:</span>
          <span className="inline-flex items-center gap-1">
            <span
              className="w-4 rounded-full"
              style={{
                height: '1.5px',
                background: `linear-gradient(90deg, ${palette.red}, ${palette.violet}, ${palette.blue})`,
              }}
            />
            100K
          </span>
          <span className="inline-flex items-center gap-1">
            <span
              className="w-4 rounded-full"
              style={{
                height: '4.5px',
                background: `linear-gradient(90deg, ${palette.red}, ${palette.violet}, ${palette.blue})`,
              }}
            />
            1M
          </span>
          <span className="inline-flex items-center gap-1">
            <span
              className="w-4 rounded-full"
              style={{
                height: '9px',
                background: `linear-gradient(90deg, ${palette.red}, ${palette.violet}, ${palette.blue})`,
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

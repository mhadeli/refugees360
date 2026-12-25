import { useEffect, useMemo, useRef, useState } from 'react';
import * as echarts from 'echarts';
import { feature } from 'topojson-client';
import worldAtlas from 'world-atlas/countries-110m.json';
import { Loader2, Pause, Play, X } from 'lucide-react';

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

const RED_ORIGIN = '#ff4242';
const RED_GLOW = 'rgba(255, 66, 66, 0.14)';
const BLUE_ASYLUM = '#00a8ff';
const BLUE_GLOW = 'rgba(0, 168, 255, 0.14)';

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

  // Detect whether this flow map is scoped to a single origin or single host country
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
  const [showAmbientArcs, setShowAmbientArcs] = useState<boolean>(true);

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

  // Load timeline bars for interactive year scrubbing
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

  // Play / pause animation across timeline years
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
    }, 1600);
    return () => window.clearInterval(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [playing, timeline]);

  // Aggregate country rings for the active perspective (Origin = Red, Asylum = Blue)
  const { primaryNodes, secondaryNodes, visibleFlows, selectedDossier, displayedTotal } =
    useMemo(() => {
      const originMap = new Map<string, { iso3: string; name: string; coords: [number, number]; total: number }>();
      const asylumMap = new Map<string, { iso3: string; name: string; coords: [number, number]; total: number }>();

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

      // Filter flows connected to selected country (if any)
      const focusedFlows = selectedIso
        ? activeFlows
            .filter((f) =>
              perspective === 'origin'
                ? f.from_iso3 === selectedIso
                : f.to_iso3 === selectedIso,
            )
            .sort((a, b) => b.value - a.value)
        : showAmbientArcs
          ? [...activeFlows].sort((a, b) => b.value - a.value).slice(0, 28)
          : [];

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
              partners: focusedFlows.slice(0, 10).map((f) => ({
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
        selectedDossier: dossier,
        displayedTotal: totalVol,
      };
    }, [activeFlows, perspective, selectedIso, showAmbientArcs]);

  const option = useMemo<echarts.EChartsCoreOption>(() => {
    const maxPrimary = Math.max(...primaryNodes.map((n) => n.total), 1);
    const maxFlow = Math.max(...visibleFlows.map((f) => f.value), 1);
    const ringColor = perspective === 'origin' ? RED_ORIGIN : BLUE_ASYLUM;
    const ringFill = perspective === 'origin' ? RED_GLOW : BLUE_GLOW;
    const partnerColor = perspective === 'origin' ? BLUE_ASYLUM : RED_ORIGIN;
    const partnerFill = perspective === 'origin' ? BLUE_GLOW : RED_GLOW;

    // Directional Red (Origin) -> Blue (Asylum) gradient flow trajectories
    const linesData = visibleFlows.map((f) => {
      const ratio = Math.max(0.15, Math.sqrt(f.value / maxFlow));
      const isFocused = Boolean(selectedIso);
      const dx = f.to_coords[0] - f.from_coords[0];
      const dy = f.to_coords[1] - f.from_coords[1];
      // Align linear gradient direction roughly with the geographic vector from origin -> asylum
      const x0 = dx >= 0 ? 0 : 1;
      const x1 = dx >= 0 ? 1 : 0;
      const y0 = dy <= 0 ? 0 : 1;
      const y1 = dy <= 0 ? 1 : 0;

      return {
        fromName: f.from_name,
        toName: f.to_name,
        coords: [f.from_coords, f.to_coords],
        value: f.value,
        lineStyle: {
          width: isFocused ? 1.4 + ratio * 3.4 : 0.8 + ratio * 2.0,
          opacity: isFocused ? 0.55 + ratio * 0.4 : 0.22 + ratio * 0.3,
          curveness: 0.24,
          color: new echarts.graphic.LinearGradient(x0, y0, x1, y1, [
            { offset: 0, color: RED_ORIGIN },
            { offset: 1, color: BLUE_ASYLUM },
          ]),
        },
      };
    });

    // Hollow proportional rings (The Refugee Project signature style)
    const primaryRings = primaryNodes.map((n, idx) => {
      const isSelected = selectedIso === n.iso3;
      const dimmed = Boolean(selectedIso) && !isSelected;
      const size = Math.max(11, Math.min(62, 10 + Math.sqrt(n.total / maxPrimary) * 52));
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
          opacity: dimmed ? 0.2 : 0.95,
          shadowBlur: isSelected ? 18 : 6,
          shadowColor: ringColor,
        },
        label: {
          show: isSelected || (!selectedIso && idx < 8),
          position: 'right',
          distance: 6,
          formatter: '{b}',
          color: isSelected ? '#ffffff' : '#cbd5e1',
          fontSize: isSelected ? 11 : 10,
          fontWeight: isSelected ? 600 : 400,
        },
      };
    });

    // Subtle crisp center pins inside each primary ring
    const centerPins = primaryNodes.map((n) => {
      const dimmed = Boolean(selectedIso) && selectedIso !== n.iso3;
      return {
        name: n.name,
        iso3: n.iso3,
        value: [n.coords[0], n.coords[1], n.total],
        symbolSize: selectedIso === n.iso3 ? 5 : 3,
        itemStyle: {
          color: ringColor,
          opacity: dimmed ? 0.25 : 0.95,
        },
      };
    });

    // Connected counterpart rings (e.g. blue host rings when an origin is selected)
    const maxPartner = Math.max(...secondaryNodes.map((n) => n.total), 1);
    const partnerRings = secondaryNodes.map((n, idx) => {
      const size = Math.max(10, Math.min(36, 9 + Math.sqrt(n.total / maxPartner) * 26));
      return {
        name: n.name,
        iso3: n.iso3,
        role: perspective === 'origin' ? 'asylum' : 'origin',
        value: [n.coords[0], n.coords[1], n.total],
        symbolSize: size,
        itemStyle: {
          color: partnerFill,
          borderColor: partnerColor,
          borderWidth: 1.6,
          opacity: 0.95,
          shadowBlur: 8,
          shadowColor: partnerColor,
        },
        label: {
          show: idx < 10,
          position: 'right',
          distance: 5,
          formatter: '{b}',
          color: '#e2e8f0',
          fontSize: 10,
        },
      };
    });

    return {
      backgroundColor: '#090b10',
      tooltip: {
        trigger: 'item',
        backgroundColor: 'rgba(10, 12, 18, 0.95)',
        borderColor: '#272c38',
        borderWidth: 1,
        textStyle: { color: '#f8fafc', fontSize: 12 },
        formatter: (params: Record<string, unknown>) => {
          if (params.seriesType === 'lines') {
            const d = params.data as { fromName: string; toName: string; value: number };
            return `<div style="font-weight:600;margin-bottom:3px">
                      <span style="color:${RED_ORIGIN}">${d.fromName}</span>
                      <span style="color:#64748b"> → </span>
                      <span style="color:${BLUE_ASYLUM}">${d.toName}</span>
                    </div>
                    <div style="color:#e2e8f0;font-family:monospace">${formatNumber(d.value)} displaced</div>`;
          }
          const d = params.data as {
            name?: string;
            value?: [number, number, number];
            role?: string;
          };
          if (d?.value) {
            const isOrig = d.role === 'origin';
            const badgeColor = isOrig ? RED_ORIGIN : BLUE_ASYLUM;
            const roleText = isOrig ? 'ORIGIN COUNTRY' : 'COUNTRY OF ASYLUM';
            return `<div style="font-size:10px;letter-spacing:0.08em;color:${badgeColor};font-weight:600">${roleText}</div>
                    <div style="font-weight:600;font-size:13px;margin:2px 0">${d.name}</div>
                    <div style="color:#cbd5e1;font-family:monospace">${formatNumber(d.value[2])} people</div>
                    <div style="color:#64748b;font-size:10px;margin-top:4px">Click ring to inspect radiating paths</div>`;
          }
          return '';
        },
      },
      geo: {
        map: 'world',
        roam: true,
        zoom: 1.28,
        center: [18, 18],
        itemStyle: {
          areaColor: '#191d26',
          borderColor: '#090b10',
          borderWidth: 0.75,
        },
        emphasis: {
          itemStyle: {
            areaColor: '#222836',
          },
          label: { show: false },
        },
      },
      series: [
        {
          name: 'Migration Paths',
          type: 'lines',
          coordinateSystem: 'geo',
          zlevel: 2,
          effect: {
            show: Boolean(selectedIso),
            period: 4.5,
            trailLength: 0.18,
            symbol: 'circle',
            symbolSize: 3.5,
            color: '#f8fafc',
          },
          data: linesData,
        },
        {
          name: 'Country Rings',
          type: 'scatter',
          coordinateSystem: 'geo',
          zlevel: 3,
          symbol: 'circle',
          cursor: 'pointer',
          data: primaryRings,
        },
        {
          name: 'Center Pins',
          type: 'scatter',
          coordinateSystem: 'geo',
          zlevel: 4,
          symbol: 'circle',
          silent: true,
          data: centerPins,
        },
        {
          name: 'Connected Countries',
          type: 'scatter',
          coordinateSystem: 'geo',
          zlevel: 4,
          symbol: 'circle',
          cursor: 'pointer',
          data: partnerRings,
        },
      ],
    };
  }, [primaryNodes, secondaryNodes, visibleFlows, perspective, selectedIso]);

  function handleChartClick(params: Record<string, unknown>) {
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
    <div className="relative overflow-hidden rounded-xl border border-slate-800/90 bg-[#090b10]">
      {/* Top-Left Refugee Project Editorial HUD */}
      <div className="pointer-events-none absolute left-4 top-3.5 z-10 flex flex-col gap-2">
        <div className="pointer-events-auto flex items-baseline gap-3">
          <span className="font-mono text-3xl font-light tracking-tight text-white tabular-nums">
            {activeYear}
          </span>
          <div className="flex flex-col">
            <span className="text-[10px] uppercase tracking-[0.14em] text-slate-400">
              {selectedDossier
                ? selectedDossier.name
                : perspective === 'origin'
                  ? 'Refugees by Origin'
                  : 'Refugees by Asylum'}
            </span>
            <span className="font-mono text-xs font-semibold text-slate-200 tabular-nums">
              {formatCompact(selectedDossier ? selectedDossier.total : displayedTotal, 'people')}{' '}
              <span className="font-sans font-normal text-slate-500">mapped</span>
            </span>
          </div>
          {yearLoading && <Loader2 className="h-3.5 w-3.5 animate-spin text-sky-400" />}
        </div>

        {/* Dual Mode Switch: ORIGIN (Red) vs ASYLUM (Blue) */}
        <div className="pointer-events-auto flex flex-wrap items-center gap-1.5">
          <div className="inline-flex rounded-full border border-slate-800 bg-[#0f131b]/90 p-0.5 backdrop-blur">
            <button
              onClick={() => {
                setPerspective('origin');
                setSelectedIso(null);
              }}
              className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wider transition ${
                perspective === 'origin'
                  ? 'bg-[#ff4242]/20 text-[#ff6b6b] ring-1 ring-[#ff4242]/50'
                  : 'text-slate-400 hover:text-slate-200'
              }`}
            >
              <span className="h-2 w-2 rounded-full border border-[#ff4242] bg-[#ff4242]/30" />
              Origin
            </button>
            <button
              onClick={() => {
                setPerspective('asylum');
                setSelectedIso(null);
              }}
              className={`inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[10px] font-semibold uppercase tracking-wider transition ${
                perspective === 'asylum'
                  ? 'bg-[#00a8ff]/20 text-[#38bdf8] ring-1 ring-[#00a8ff]/50'
                  : 'text-slate-400 hover:text-slate-200'
              }`}
            >
              <span className="h-2 w-2 rounded-full border border-[#00a8ff] bg-[#00a8ff]/30" />
              Asylum
            </button>
          </div>

          {!selectedIso && (
            <button
              onClick={() => setShowAmbientArcs((v) => !v)}
              className={`rounded-full border px-2.5 py-1 text-[10px] font-medium transition ${
                showAmbientArcs
                  ? 'border-slate-700 bg-[#0f131b]/90 text-slate-200'
                  : 'border-slate-800 bg-[#0f131b]/60 text-slate-500 hover:text-slate-300'
              }`}
            >
              {showAmbientArcs ? 'Paths: On' : 'Rings Only'}
            </button>
          )}

          {selectedIso && (
            <button
              onClick={() => setSelectedIso(null)}
              className="inline-flex items-center gap-1 rounded-full border border-slate-700 bg-[#0f131b]/90 px-2.5 py-1 text-[10px] font-medium text-slate-200 hover:border-slate-500"
            >
              <X className="h-3 w-3" /> Clear focus
            </button>
          )}
        </div>
      </div>

      {/* Right Floating Country Dossier Drawer (on ring click) */}
      {selectedDossier && (
        <aside className="absolute right-3 top-3 z-10 w-64 rounded-xl border border-slate-800/90 bg-[#0c0f16]/92 p-3.5 shadow-2xl backdrop-blur">
          <div className="flex items-start justify-between gap-2">
            <div>
              <div
                className="text-[9px] font-semibold uppercase tracking-[0.14em]"
                style={{ color: perspective === 'origin' ? RED_ORIGIN : BLUE_ASYLUM }}
              >
                {perspective === 'origin' ? 'Fleeing From' : 'Hosted In'} · {activeYear}
              </div>
              <h4 className="mt-0.5 text-sm font-semibold text-white">{selectedDossier.name}</h4>
              <div className="font-mono text-xs text-slate-300 tabular-nums">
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
            <div className="max-h-56 space-y-2 overflow-y-auto pr-1">
              {selectedDossier.partners.map((p) => {
                const pct = Math.min(100, (p.value / selectedDossier.total) * 100);
                return (
                  <div key={p.iso3} className="space-y-0.5">
                    <div className="flex items-center justify-between text-[11px]">
                      <span className="truncate text-slate-200 pr-2">{p.name}</span>
                      <span className="font-mono text-[10px] text-slate-400 tabular-nums">
                        {formatCompact(p.value, 'people')}
                      </span>
                    </div>
                    <div className="h-1 w-full overflow-hidden rounded-full bg-slate-800">
                      <div
                        className="h-full rounded-full"
                        style={{
                          width: `${Math.max(4, pct)}%`,
                          background: `linear-gradient(90deg, ${RED_ORIGIN}, ${BLUE_ASYLUM})`,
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

      {/* Main Obsidian World Canvas */}
      <EChartBox option={option} height={460} onChartClick={handleChartClick} />

      {/* Bottom Interactive Chronological Bar-Chart Timeline (The Refugee Project signature) */}
      {enableTimeline && timeline.length > 0 && (
        <div className="border-t border-slate-800/80 bg-[#0b0e14] px-4 py-2.5">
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
                          backgroundColor: isCurrent ? activeColor : '#2a3242',
                          opacity: isCurrent ? 1 : 0.75,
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

      {/* Subtle Minimal Legend Bar */}
      <div className="flex flex-wrap items-center gap-4 border-t border-slate-900 bg-[#080a0f] px-4 py-2 text-[10px] text-slate-400">
        <span className="inline-flex items-center gap-1.5">
          <span className="h-2.5 w-2.5 rounded-full border-[1.5px] border-[#ff4242] bg-[#ff4242]/15" />
          Origin ring (proportional)
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="h-2.5 w-2.5 rounded-full border-[1.5px] border-[#00a8ff] bg-[#00a8ff]/15" />
          Asylum ring (proportional)
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span
            className="h-0.5 w-5 rounded-full"
            style={{ background: `linear-gradient(90deg, ${RED_ORIGIN}, ${BLUE_ASYLUM})` }}
          />
          Origin → Asylum trajectory
        </span>
        <span className="ml-auto text-slate-500">
          Click any ring to radiate paths · Scroll to zoom
        </span>
      </div>
    </div>
  );
}

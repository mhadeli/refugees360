import { useEffect, useRef } from 'react';
import * as echarts from 'echarts';

interface EChartBoxProps {
  option: echarts.EChartsCoreOption;
  height?: number;
  onChartClick?: (params: Record<string, unknown>) => void;
  onChartReady?: (chart: echarts.ECharts | null) => void;
}

export function EChartBox({ option, height = 340, onChartClick, onChartReady }: EChartBoxProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const instanceRef = useRef<echarts.ECharts | null>(null);
  const clickHandlerRef = useRef(onChartClick);
  clickHandlerRef.current = onChartClick;
  const readyHandlerRef = useRef(onChartReady);
  readyHandlerRef.current = onChartReady;

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    const chart = echarts.init(el, undefined, { renderer: 'canvas' });
    instanceRef.current = chart;
    readyHandlerRef.current?.(chart);

    chart.on('click', (params: unknown) => {
      clickHandlerRef.current?.(params as Record<string, unknown>);
    });

    const observer = new ResizeObserver(() => {
      chart.resize();
    });
    observer.observe(el);

    return () => {
      observer.disconnect();
      readyHandlerRef.current?.(null);
      chart.dispose();
      instanceRef.current = null;
    };
  }, []);

  useEffect(() => {
    instanceRef.current?.setOption(option, { notMerge: true });
  }, [option]);

  return <div ref={containerRef} style={{ width: '100%', height }} />;
}

export function downloadChartPng(
  chart: echarts.ECharts | null,
  filename: string,
  isDark: boolean,
) {
  if (!chart) return;
  const url = chart.getDataURL({
    type: 'png',
    pixelRatio: 2,
    backgroundColor: isDark ? '#0f172a' : '#ffffff',
  });
  const a = document.createElement('a');
  a.href = url;
  a.download = `${filename.toLowerCase().replace(/[^a-z0-9]+/g, '-').slice(0, 48)}.png`;
  a.click();
}

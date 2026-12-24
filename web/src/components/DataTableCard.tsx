import { useMemo, useState } from 'react';
import { ArrowDown, ArrowUp, Download, Search } from 'lucide-react';

import type { TableColumn } from '../types';
import { formatCompact, formatNumber } from '../lib/api';

interface DataTableCardProps {
  title: string;
  columns: TableColumn[];
  rows: Record<string, unknown>[];
}

export function DataTableCard({ title, columns, rows }: DataTableCardProps) {
  const [filter, setFilter] = useState('');
  const [sortKey, setSortKey] = useState<string | null>(null);
  const [sortDir, setSortDir] = useState<'asc' | 'desc'>('desc');

  const filtered = useMemo(() => {
    const q = filter.trim().toLowerCase();
    let list = q
      ? rows.filter((row) =>
          columns.some((col) => String(row[col.key] ?? '').toLowerCase().includes(q)),
        )
      : [...rows];

    if (sortKey) {
      list.sort((a, b) => {
        const av = a[sortKey];
        const bv = b[sortKey];
        const an = Number(av);
        const bn = Number(bv);
        let cmp = 0;
        if (!Number.isNaN(an) && !Number.isNaN(bn)) {
          cmp = an - bn;
        } else {
          cmp = String(av ?? '').localeCompare(String(bv ?? ''));
        }
        return sortDir === 'asc' ? cmp : -cmp;
      });
    }
    return list;
  }, [rows, columns, filter, sortKey, sortDir]);

  function toggleSort(key: string) {
    if (sortKey === key) {
      setSortDir((d) => (d === 'desc' ? 'asc' : 'desc'));
    } else {
      setSortKey(key);
      setSortDir('desc');
    }
  }

  function exportCsv() {
    const header = columns.map((c) => `"${c.label.replace(/"/g, '""')}"`).join(',');
    const body = filtered
      .map((row) =>
        columns
          .map((c) => {
            const val = row[c.key] ?? '';
            return `"${String(val).replace(/"/g, '""')}"`;
          })
          .join(','),
      )
      .join('\n');
    const blob = new Blob([`${header}\n${body}`], { type: 'text/csv;charset=utf-8;' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `${title.toLowerCase().replace(/[^a-z0-9]+/g, '-').slice(0, 48)}.csv`;
    a.click();
    URL.revokeObjectURL(url);
  }

  return (
    <div>
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div className="relative flex-1 min-w-[180px] max-w-xs">
          <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-400" />
          <input
            type="text"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            placeholder="Filter rows..."
            className="w-full rounded-lg border border-slate-700/80 bg-slate-950/70 py-1.5 pl-8 pr-3 text-xs text-slate-200 placeholder-slate-500 focus:border-sky-500 focus:outline-none"
          />
        </div>
        <button
          onClick={exportCsv}
          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800/70 px-2.5 py-1.5 text-xs font-medium text-slate-200 transition hover:border-sky-500/60 hover:text-sky-300"
        >
          <Download className="h-3.5 w-3.5" />
          Export CSV
        </button>
      </div>

      <div className="overflow-x-auto rounded-lg border border-slate-800">
        <table className="w-full border-collapse text-left text-xs">
          <thead className="bg-slate-900/90 text-[11px] uppercase tracking-wider text-slate-400">
            <tr>
              {columns.map((col) => (
                <th
                  key={col.key}
                  onClick={() => toggleSort(col.key)}
                  className={`cursor-pointer select-none px-3 py-2.5 font-semibold transition hover:text-slate-200 ${
                    col.align === 'right' ? 'text-right' : 'text-left'
                  }`}
                >
                  <span className="inline-flex items-center gap-1">
                    {col.label}
                    {sortKey === col.key &&
                      (sortDir === 'asc' ? (
                        <ArrowUp className="h-3 w-3 text-sky-400" />
                      ) : (
                        <ArrowDown className="h-3 w-3 text-sky-400" />
                      ))}
                  </span>
                </th>
              ))}
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-800/80 bg-slate-950/40">
            {filtered.map((row, i) => (
              <tr key={i} className="transition hover:bg-slate-800/40">
                {columns.map((col) => {
                  const raw = row[col.key];
                  const num = Number(raw);
                  let display = String(raw ?? '—');
                  if (!Number.isNaN(num) && raw !== '' && raw !== null && raw !== undefined) {
                    if (col.format === 'number') display = formatNumber(num);
                    else if (col.format === 'currency') display = formatCompact(num, 'usd');
                    else if (col.format === 'percent') display = `${num.toFixed(1)}%`;
                  }
                  return (
                    <td
                      key={col.key}
                      className={`whitespace-nowrap px-3 py-2 text-slate-200 ${
                        col.align === 'right' ? 'text-right font-mono tabular-nums' : ''
                      }`}
                    >
                      {display}
                    </td>
                  );
                })}
              </tr>
            ))}
            {filtered.length === 0 && (
              <tr>
                <td colSpan={columns.length} className="px-3 py-6 text-center text-slate-500">
                  No matching rows.
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
}

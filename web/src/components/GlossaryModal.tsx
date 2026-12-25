import { BookOpen, X } from 'lucide-react';

const TERMS = [
  {
    term: 'Refugees (UNHCR Mandate)',
    definition:
      'People forced to flee across an international border because of persecution, war, or violence, and recognized under international law (1951 Convention / regional instruments).',
  },
  {
    term: 'Asylum-Seekers',
    definition:
      'Individuals who have sought international protection across a border and whose formal claim for refugee status has not yet been finally decided.',
  },
  {
    term: 'Internally Displaced Persons (IDPs)',
    definition:
      'People forced to flee their homes due to conflict, violence, or disasters who remain within the borders of their own country.',
  },
  {
    term: 'Other People in Need of International Protection (OIP)',
    definition:
      'People outside their country of origin who need international protection (e.g. many displaced Venezuelans) who have not been formally classified as refugees or asylum-seekers.',
  },
  {
    term: 'Stateless Persons',
    definition:
      'Individuals not considered as a national by any State under the operation of its law.',
  },
  {
    term: 'Durable Solutions',
    definition:
      'Long-term pathways out of displacement: Voluntary Repatriation (safe return home), Third-Country Resettlement, or Local Integration / Naturalization.',
  },
];

export function GlossaryModal({ open, onClose }: { open: boolean; onClose: () => void }) {
  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/60 p-4 backdrop-blur-sm">
      <div className="w-full max-w-xl rounded-2xl border border-slate-200 bg-white p-5 shadow-2xl dark:border-slate-700 dark:bg-slate-900">
        <div className="mb-4 flex items-center justify-between">
          <div className="flex items-center gap-2">
            <BookOpen className="h-4 w-4 text-sky-600 dark:text-sky-400" />
            <h2 className="text-sm font-semibold text-slate-900 dark:text-white">
              Humanitarian Terminology Guide
            </h2>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg p-1 text-slate-500 hover:bg-slate-100 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-slate-800 dark:hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="space-y-3 max-h-[65vh] overflow-y-auto pr-1">
          {TERMS.map((item) => (
            <div
              key={item.term}
              className="rounded-xl border border-slate-200 bg-slate-50 p-3 dark:border-slate-800 dark:bg-slate-950/60"
            >
              <div className="text-xs font-semibold text-sky-700 dark:text-sky-300">
                {item.term}
              </div>
              <p className="mt-1 text-xs leading-relaxed text-slate-600 dark:text-slate-300">
                {item.definition}
              </p>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

import { useEffect, useRef, useState } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import {
  AlertTriangle,
  CheckCircle2,
  History,
  Loader2,
  Plus,
  Send,
  Sparkles,
  Trash2,
} from 'lucide-react';

import type { ChatTurnUI, ConversationSummary } from '../types';

const STARTER_PROMPTS = [
  'Give me a 360° overview of the Sudan crisis: displacement stats, movement corridors, top donors & NGOs, and latest updates.',
  'Which host countries carry the highest refugee burden per 1,000 inhabitants relative to GDP (UNHCR × World Bank)?',
  'Show monthly EU first-time asylum applications since 2024 using Eurostat and compare top origins.',
  'Break down UNRWA Palestine refugees and global conflict IDPs (IDMC) trends over the last decade.',
];

interface ChatPaneProps {
  turns: ChatTurnUI[];
  loading: boolean;
  statusMessage: string;
  activeTools: string[];
  geminiConfigured: boolean;
  conversations: ConversationSummary[];
  activeConversationId: string | null;
  onSend: (message: string) => void;
  onNewChat: () => void;
  onSelectConversation: (id: string) => void;
  onDeleteConversation: (id: string) => void;
  onFocusTurnVisuals: (turn: ChatTurnUI) => void;
}

export function ChatPane({
  turns,
  loading,
  statusMessage,
  activeTools,
  geminiConfigured,
  conversations,
  activeConversationId,
  onSend,
  onNewChat,
  onSelectConversation,
  onDeleteConversation,
  onFocusTurnVisuals,
}: ChatPaneProps) {
  const [input, setInput] = useState('');
  const [showHistory, setShowHistory] = useState(false);
  const bottomRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [turns, activeTools, statusMessage]);

  function submit(e?: React.FormEvent) {
    e?.preventDefault();
    const trimmed = input.trim();
    if (!trimmed || loading) return;
    setInput('');
    onSend(trimmed);
  }

  return (
    <div className="flex h-full flex-col border-r border-slate-200 bg-white dark:border-slate-800/90 dark:bg-slate-950/90">
      {/* Chat Toolbar */}
      <div className="flex items-center justify-between border-b border-slate-200 px-4 py-2.5 dark:border-slate-800/80">
        <div className="flex items-center gap-2">
          <Sparkles className="h-4 w-4 text-sky-600 dark:text-sky-400" />
          <span className="text-xs font-semibold uppercase tracking-wider text-slate-700 dark:text-slate-300">
            Intelligence Analyst
          </span>
        </div>
        <div className="flex items-center gap-1.5">
          <button
            onClick={() => setShowHistory((v) => !v)}
            className={`inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11px] font-medium transition ${
              showHistory
                ? 'border-sky-500/60 bg-sky-500/15 text-sky-700 dark:text-sky-300'
                : 'border-slate-200 bg-slate-50 text-slate-600 hover:border-slate-300 dark:border-slate-800 dark:bg-slate-900 dark:text-slate-300 dark:hover:border-slate-700'
            }`}
          >
            <History className="h-3 w-3" />
            History ({conversations.length})
          </button>
          <button
            onClick={onNewChat}
            className="inline-flex items-center gap-1 rounded-lg border border-slate-200 bg-slate-50 px-2 py-1 text-[11px] font-medium text-slate-600 transition hover:border-sky-500/60 hover:text-sky-600 dark:border-slate-800 dark:bg-slate-900 dark:text-slate-300 dark:hover:text-sky-300"
          >
            <Plus className="h-3 w-3" />
            New
          </button>
        </div>
      </div>

      {/* Saved Conversations Drawer */}
      {showHistory && (
        <div className="max-h-52 overflow-y-auto border-b border-slate-200 bg-slate-50 p-2 space-y-1 dark:border-slate-800 dark:bg-slate-900/70">
          {conversations.length === 0 && (
            <p className="p-2 text-center text-xs text-slate-500">No saved briefings yet.</p>
          )}
          {conversations.map((c) => (
            <div
              key={c.id}
              className={`group flex items-center justify-between rounded-lg px-2.5 py-1.5 text-xs transition ${
                c.id === activeConversationId
                  ? 'bg-sky-500/15 text-sky-800 dark:bg-sky-500/20 dark:text-sky-200'
                  : 'text-slate-700 hover:bg-slate-200/70 dark:text-slate-300 dark:hover:bg-slate-800/80'
              }`}
            >
              <button
                onClick={() => {
                  onSelectConversation(c.id);
                  setShowHistory(false);
                }}
                className="flex-1 truncate text-left"
              >
                {c.title}
              </button>
              <button
                onClick={() => onDeleteConversation(c.id)}
                className="ml-2 opacity-0 transition group-hover:opacity-100 text-slate-500 hover:text-rose-500 dark:hover:text-rose-400"
                title="Delete conversation"
              >
                <Trash2 className="h-3.5 w-3.5" />
              </button>
            </div>
          ))}
        </div>
      )}

      {/* Gemini Key Banner if missing */}
      {!geminiConfigured && (
        <div className="mx-3 mt-3 rounded-xl border border-amber-400/50 bg-amber-50 p-3 text-xs text-amber-900 dark:border-amber-500/40 dark:bg-amber-500/10 dark:text-amber-200">
          <div className="flex items-center gap-1.5 font-semibold">
            <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
            Add your Gemini API Key to enable chat
          </div>
          <p className="mt-1 text-[11px] opacity-85">
            Copy <code className="rounded bg-black/10 px-1 dark:bg-black/30">.env.example</code> to{' '}
            <code className="rounded bg-black/10 px-1 dark:bg-black/30">.env</code>, set{' '}
            <code className="rounded bg-black/10 px-1 dark:bg-black/30">GEMINI_API_KEY</code>, and
            restart <code className="rounded bg-black/10 px-1 dark:bg-black/30">cargo run</code>.
          </p>
        </div>
      )}

      {/* Messages Feed */}
      <div className="flex-1 overflow-y-auto px-4 py-4 space-y-4">
        {turns.length === 0 && (
          <div className="space-y-4 pt-2">
            <div>
              <h2 className="text-base font-semibold text-slate-900 dark:text-white">
                Ask anything about global refugees &amp; displacement
              </h2>
              <p className="mt-1 text-xs leading-relaxed text-slate-600 dark:text-slate-400">
                Every chart, movement map, table, and player profile is queried live from official{' '}
                <strong className="text-slate-800 dark:text-slate-200">UNHCR</strong>,{' '}
                <strong className="text-slate-800 dark:text-slate-200">World Bank</strong>,{' '}
                <strong className="text-slate-800 dark:text-slate-200">UN OCHA FTS</strong>,{' '}
                <strong className="text-slate-800 dark:text-slate-200">Eurostat</strong>,{' '}
                <strong className="text-slate-800 dark:text-slate-200">GDELT</strong>, and{' '}
                <strong className="text-slate-800 dark:text-slate-200">UN News</strong>{' '}
                datasets—zero invented numbers.
              </p>
            </div>

            <div className="space-y-2">
              <div className="text-[10px] font-semibold uppercase tracking-wider text-slate-500">
                Try a 360° briefing
              </div>
              {STARTER_PROMPTS.map((prompt, i) => (
                <button
                  key={i}
                  onClick={() => onSend(prompt)}
                  disabled={loading}
                  className="w-full rounded-xl border border-slate-200 bg-slate-50/90 p-3 text-left text-xs leading-relaxed text-slate-700 transition hover:border-sky-500/60 hover:bg-sky-50/50 hover:text-slate-950 disabled:opacity-50 dark:border-slate-800 dark:bg-slate-900/60 dark:text-slate-300 dark:hover:border-sky-500/50 dark:hover:bg-slate-900 dark:hover:text-white"
                >
                  {prompt}
                </button>
              ))}
            </div>
          </div>
        )}

        {turns.map((turn) => (
          <div key={turn.id} className={turn.role === 'user' ? 'flex justify-end' : 'space-y-2'}>
            {turn.role === 'user' ? (
              <div className="max-w-[88%] rounded-2xl rounded-tr-sm border border-sky-500/30 bg-sky-600 px-3.5 py-2.5 text-xs leading-relaxed text-white dark:bg-sky-600/25 dark:text-sky-50">
                {turn.content}
              </div>
            ) : (
              <div className="rounded-2xl border border-slate-200 bg-slate-50 p-3.5 space-y-2.5 dark:border-slate-800/90 dark:bg-slate-900/60">
                {turn.toolsUsed.length > 0 && (
                  <div className="flex flex-wrap gap-1.5">
                    {Array.from(new Set(turn.toolsUsed)).map((t) => (
                      <span
                        key={t}
                        className="inline-flex items-center gap-1 rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2 py-0.5 text-[10px] font-medium text-emerald-700 dark:border-emerald-500/25 dark:text-emerald-300"
                      >
                        <CheckCircle2 className="h-2.5 w-2.5" />
                        {t}
                      </span>
                    ))}
                  </div>
                )}

                {turn.error ? (
                  <div className="rounded-lg border border-rose-400/50 bg-rose-50 p-2.5 text-xs text-rose-800 dark:border-rose-500/40 dark:bg-rose-500/10 dark:text-rose-200">
                    {turn.error}
                  </div>
                ) : (
                  <div className="prose-brief text-xs text-slate-700 dark:text-slate-200">
                    <ReactMarkdown remarkPlugins={[remarkGfm]}>{turn.content}</ReactMarkdown>
                  </div>
                )}

                {turn.visuals.length > 0 && (
                  <button
                    onClick={() => onFocusTurnVisuals(turn)}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-sky-500/30 bg-sky-500/10 px-2.5 py-1 text-[11px] font-medium text-sky-700 transition hover:bg-sky-500/20 dark:text-sky-300"
                  >
                    View {turn.visuals.length} visual artifact
                    {turn.visuals.length > 1 ? 's' : ''} in canvas →
                  </button>
                )}

                {turn.followUps && turn.followUps.length > 0 && (
                  <div className="pt-1 flex flex-wrap gap-1.5">
                    {turn.followUps.map((q, idx) => (
                      <button
                        key={idx}
                        onClick={() => onSend(q)}
                        disabled={loading}
                        className="rounded-full border border-slate-300 bg-white px-2.5 py-1 text-[11px] text-slate-700 transition hover:border-sky-500 hover:text-sky-700 dark:border-slate-700/80 dark:bg-slate-950/70 dark:text-slate-300 dark:hover:border-sky-500/60 dark:hover:text-sky-200"
                      >
                        {q}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            )}
          </div>
        ))}

        {/* Live Progress Indicator */}
        {loading && (
          <div className="rounded-2xl border border-slate-200 bg-slate-50 p-3.5 space-y-2 dark:border-slate-800 dark:bg-slate-900/70">
            <div className="flex items-center gap-2 text-xs font-medium text-sky-600 dark:text-sky-300">
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
              {statusMessage || 'Analyzing humanitarian data...'}
            </div>
            {activeTools.length > 0 && (
              <div className="space-y-1 pl-5">
                {activeTools.map((label, idx) => (
                  <div key={idx} className="text-[11px] text-slate-500 dark:text-slate-400">
                    • {label}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
        <div ref={bottomRef} />
      </div>

      {/* Input Composer */}
      <form onSubmit={submit} className="border-t border-slate-200 p-3 dark:border-slate-800/80">
        <div className="flex items-end gap-2 rounded-xl border border-slate-300 bg-slate-50 p-2 focus-within:border-sky-500 dark:border-slate-700/80 dark:bg-slate-900/80 dark:focus-within:border-sky-500/70">
          <textarea
            rows={2}
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && !e.shiftKey) {
                e.preventDefault();
                submit();
              }
            }}
            placeholder="Ask about refugee stats, corridors, donors, NGOs, or a 360° crisis overview..."
            className="flex-1 resize-none bg-transparent px-1.5 py-1 text-xs text-slate-900 placeholder-slate-400 focus:outline-none dark:text-slate-100 dark:placeholder-slate-500"
          />
          <button
            type="submit"
            disabled={loading || !input.trim()}
            className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-sky-600 text-white transition hover:bg-sky-500 disabled:bg-slate-200 disabled:text-slate-400 dark:bg-sky-500 dark:text-slate-950 dark:hover:bg-sky-400 dark:disabled:bg-slate-800 dark:disabled:text-slate-500"
          >
            <Send className="h-3.5 w-3.5" />
          </button>
        </div>
      </form>
    </div>
  );
}

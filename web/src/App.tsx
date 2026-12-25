import { useCallback, useEffect, useState } from 'react';
import {
  BookOpen,
  Compass,
  Globe2,
  Layers,
  Loader2,
  Moon,
  Pin,
  RefreshCw,
  Sun,
} from 'lucide-react';

import type {
  ChatTurnUI,
  ConversationSummary,
  HealthInfo,
  PinnedVisualRecord,
  VisualBlock,
} from './types';
import {
  deleteConversation,
  deletePinned,
  fetchConversationMessages,
  fetchConversations,
  fetchGlobalOverview,
  fetchHealth,
  fetchPinned,
  pinVisual,
  streamChat,
} from './lib/api';
import { ChatPane } from './components/ChatPane';
import { VisualRenderer } from './components/VisualRenderer';
import { GlossaryModal } from './components/GlossaryModal';

type CanvasTab = 'briefing' | 'global' | 'pinned';
type ThemeMode = 'dark' | 'light';

export default function App() {
  const [theme, setTheme] = useState<ThemeMode>(() => {
    const saved = window.localStorage.getItem('refugee360_theme');
    return saved === 'light' ? 'light' : 'dark';
  });

  useEffect(() => {
    document.documentElement.classList.toggle('dark', theme === 'dark');
    window.localStorage.setItem('refugee360_theme', theme);
  }, [theme]);

  const [health, setHealth] = useState<HealthInfo | null>(null);
  const [conversations, setConversations] = useState<ConversationSummary[]>([]);
  const [activeConvId, setActiveConvId] = useState<string | null>(null);
  const [turns, setTurns] = useState<ChatTurnUI[]>([]);

  const [briefingVisuals, setBriefingVisuals] = useState<VisualBlock[]>([]);
  const [globalVisuals, setGlobalVisuals] = useState<VisualBlock[]>([]);
  const [globalLoading, setGlobalLoading] = useState(true);
  const [globalError, setGlobalError] = useState<string | null>(null);

  const [pinned, setPinned] = useState<PinnedVisualRecord[]>([]);
  const [activeTab, setActiveTab] = useState<CanvasTab>('global');
  const [glossaryOpen, setGlossaryOpen] = useState(false);

  const [chatLoading, setChatLoading] = useState(false);
  const [statusMessage, setStatusMessage] = useState('');
  const [activeTools, setActiveTools] = useState<string[]>([]);

  const loadGlobal = useCallback(async () => {
    setGlobalLoading(true);
    setGlobalError(null);
    try {
      const data = await fetchGlobalOverview();
      setGlobalVisuals(data.visuals);
    } catch (e) {
      setGlobalError(e instanceof Error ? e.message : 'Unable to fetch live UNHCR/OCHA snapshot');
    } finally {
      setGlobalLoading(false);
    }
  }, []);

  useEffect(() => {
    fetchHealth().then(setHealth).catch(() => null);
    fetchConversations().then(setConversations).catch(() => null);
    fetchPinned().then(setPinned).catch(() => null);
    loadGlobal();
  }, [loadGlobal]);

  async function handleSend(message: string) {
    const userTurn: ChatTurnUI = {
      id: `user-${Date.now()}`,
      role: 'user',
      content: message,
      visuals: [],
      toolsUsed: [],
    };
    setTurns((prev) => [...prev, userTurn]);
    setChatLoading(true);
    setStatusMessage('Connecting to Refugee360 engine...');
    setActiveTools([]);

    const streamedVisuals: VisualBlock[] = [];
    const toolsUsed: string[] = [];
    let finalMarkdown = '';
    let followUps: string[] = [];
    let errorMsg: string | undefined;

    await streamChat(activeConvId, message, (ev) => {
      switch (ev.event) {
        case 'status':
          setStatusMessage(ev.message);
          break;
        case 'tool_call':
          toolsUsed.push(ev.name);
          setActiveTools((prev) => [...prev, ev.label]);
          break;
        case 'visual':
          streamedVisuals.push(ev.block);
          setBriefingVisuals([...streamedVisuals]);
          setActiveTab('briefing');
          break;
        case 'answer':
          finalMarkdown = ev.markdown;
          followUps = ev.follow_ups;
          break;
        case 'done':
          setActiveConvId(ev.conversation_id);
          fetchConversations().then(setConversations).catch(() => null);
          break;
        case 'error':
          errorMsg = ev.message;
          break;
      }
    });

    const assistantTurn: ChatTurnUI = {
      id: `asst-${Date.now()}`,
      role: 'assistant',
      content: finalMarkdown || (errorMsg ? '' : 'Done.'),
      visuals: streamedVisuals,
      toolsUsed,
      followUps,
      error: errorMsg,
    };

    setTurns((prev) => [...prev, assistantTurn]);
    setChatLoading(false);
    setStatusMessage('');
    setActiveTools([]);
  }

  async function handleSelectConversation(id: string) {
    setActiveConvId(id);
    const msgs = await fetchConversationMessages(id);
    const mapped: ChatTurnUI[] = msgs.map((m) => ({
      id: m.id,
      role: m.role,
      content: m.content,
      visuals: m.visuals,
      toolsUsed: m.tools_used,
    }));
    setTurns(mapped);
    const lastWithVisuals = [...mapped].reverse().find((m) => m.visuals.length > 0);
    if (lastWithVisuals) {
      setBriefingVisuals(lastWithVisuals.visuals);
      setActiveTab('briefing');
    }
  }

  async function handleDeleteConversation(id: string) {
    await deleteConversation(id);
    setConversations((prev) => prev.filter((c) => c.id !== id));
    if (activeConvId === id) {
      handleNewChat();
    }
  }

  function handleNewChat() {
    setActiveConvId(null);
    setTurns([]);
    setBriefingVisuals([]);
    setActiveTab('global');
  }

  async function handlePin(title: string, visual: VisualBlock) {
    try {
      const rec = await pinVisual(title, visual);
      setPinned((prev) => [rec, ...prev]);
    } catch {
      // ignore
    }
  }

  async function handleUnpin(id: string) {
    await deletePinned(id);
    setPinned((prev) => prev.filter((p) => p.id !== id));
  }

  return (
    <div className="flex h-screen flex-col overflow-hidden bg-slate-100 text-slate-900 transition-colors dark:bg-slate-950 dark:text-slate-100">
      {/* Top Header */}
      <header className="flex h-13 shrink-0 items-center justify-between border-b border-slate-200 bg-white/95 px-4 dark:border-slate-800/90 dark:bg-slate-950/95">
        <div className="flex items-center gap-3">
          <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-gradient-to-br from-sky-500 to-emerald-500 text-white shadow-lg shadow-sky-500/20 dark:text-slate-950">
            <Globe2 className="h-4.5 w-4.5" />
          </div>
          <div>
            <div className="flex items-center gap-2">
              <span className="text-sm font-bold tracking-tight text-slate-900 dark:text-white">
                Refugee360
              </span>
              <span className="rounded-full border border-sky-500/30 bg-sky-500/10 px-2 py-0.5 text-[10px] font-semibold text-sky-700 dark:text-sky-300">
                Rust + Gemini
              </span>
            </div>
            <p className="text-[10px] text-slate-500 dark:text-slate-400">
              360° Humanitarian Displacement, Corridors, Players &amp; Funding Intelligence
            </p>
          </div>
        </div>

        {/* Center Canvas Mode Switcher */}
        <div className="flex items-center rounded-xl border border-slate-200 bg-slate-100 p-1 dark:border-slate-800 dark:bg-slate-900/80">
          <button
            onClick={() => setActiveTab('briefing')}
            className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1 text-xs font-medium transition ${
              activeTab === 'briefing'
                ? 'bg-white text-sky-700 shadow-xs dark:bg-sky-500/20 dark:text-sky-300 dark:shadow-none'
                : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
            }`}
          >
            <Layers className="h-3.5 w-3.5" />
            Active Briefing
            {briefingVisuals.length > 0 && (
              <span className="rounded-full bg-sky-500/20 px-1.5 text-[10px] text-sky-700 dark:bg-sky-500/30 dark:text-sky-200">
                {briefingVisuals.length}
              </span>
            )}
          </button>
          <button
            onClick={() => setActiveTab('global')}
            className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1 text-xs font-medium transition ${
              activeTab === 'global'
                ? 'bg-white text-sky-700 shadow-xs dark:bg-sky-500/20 dark:text-sky-300 dark:shadow-none'
                : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
            }`}
          >
            <Compass className="h-3.5 w-3.5" />
            Global 360° Live
          </button>
          <button
            onClick={() => setActiveTab('pinned')}
            className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1 text-xs font-medium transition ${
              activeTab === 'pinned'
                ? 'bg-white text-sky-700 shadow-xs dark:bg-sky-500/20 dark:text-sky-300 dark:shadow-none'
                : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
            }`}
          >
            <Pin className="h-3.5 w-3.5" />
            Pinned ({pinned.length})
          </button>
        </div>

        {/* Right Utility Controls */}
        <div className="flex items-center gap-2">
          {health && (
            <span
              className={`hidden md:inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[10px] font-medium ${
                health.gemini_configured
                  ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300'
                  : 'border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-300'
              }`}
            >
              <span
                className={`h-1.5 w-1.5 rounded-full ${
                  health.gemini_configured ? 'bg-emerald-500 dark:bg-emerald-400' : 'bg-amber-400'
                }`}
              />
              {health.gemini_configured ? health.gemini_model : 'API Key Needed'}
            </span>
          )}

          {/* Night / Light Mode Toggle */}
          <button
            onClick={() => setTheme((t) => (t === 'dark' ? 'light' : 'dark'))}
            title={theme === 'dark' ? 'Switch to Light Mode' : 'Switch to Night Mode'}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:border-sky-500/60 hover:text-sky-600 dark:border-slate-800 dark:bg-slate-900 dark:text-slate-300 dark:hover:border-sky-500/50 dark:hover:text-sky-300"
          >
            {theme === 'dark' ? (
              <>
                <Sun className="h-3.5 w-3.5 text-amber-400" />
                <span className="hidden sm:inline">Light</span>
              </>
            ) : (
              <>
                <Moon className="h-3.5 w-3.5 text-indigo-500" />
                <span className="hidden sm:inline">Night</span>
              </>
            )}
          </button>

          <button
            onClick={() => setGlossaryOpen(true)}
            className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:border-sky-500/60 hover:text-sky-600 dark:border-slate-800 dark:bg-slate-900 dark:text-slate-300 dark:hover:border-sky-500/50 dark:hover:text-sky-300"
          >
            <BookOpen className="h-3.5 w-3.5" />
            Glossary
          </button>
        </div>
      </header>

      {/* Main Split Workspace */}
      <main className="grid flex-1 min-h-0 grid-cols-1 lg:grid-cols-12">
        {/* Left: Conversational Chat (4 cols) */}
        <div className="min-h-0 lg:col-span-4 xl:col-span-4 h-full">
          <ChatPane
            turns={turns}
            loading={chatLoading}
            statusMessage={statusMessage}
            activeTools={activeTools}
            geminiConfigured={health?.gemini_configured ?? true}
            conversations={conversations}
            activeConversationId={activeConvId}
            onSend={handleSend}
            onNewChat={handleNewChat}
            onSelectConversation={handleSelectConversation}
            onDeleteConversation={handleDeleteConversation}
            onFocusTurnVisuals={(turn) => {
              setBriefingVisuals(turn.visuals);
              setActiveTab('briefing');
            }}
          />
        </div>

        {/* Right: Interactive 360° Visual Canvas (8 cols) */}
        <div className="min-h-0 overflow-y-auto bg-slate-100/80 p-5 dark:bg-[radial-gradient(ellipse_at_top,_rgba(14,165,233,0.08),_transparent_55%)] lg:col-span-8 xl:col-span-8">
          {activeTab === 'briefing' && (
            <div className="mx-auto max-w-5xl space-y-5">
              {briefingVisuals.length === 0 ? (
                <div className="flex flex-col items-center justify-center rounded-2xl border border-dashed border-slate-300 bg-white/70 py-20 text-center dark:border-slate-800 dark:bg-slate-900/30">
                  <Layers className="h-8 w-8 text-slate-400 dark:text-slate-600" />
                  <h3 className="mt-3 text-sm font-semibold text-slate-800 dark:text-slate-200">
                    Your custom visual canvas is ready
                  </h3>
                  <p className="mt-1 max-w-md text-xs text-slate-500 dark:text-slate-400">
                    Ask a question in the chat on the left—Refugee360 will query UNHCR, OCHA FTS,
                    and field briefs in parallel and render interactive charts, flow maps, tables,
                    and player profiles here.
                  </p>
                </div>
              ) : (
                briefingVisuals.map((block) => (
                  <VisualRenderer key={block.id} block={block} theme={theme} onPin={handlePin} />
                ))
              )}
            </div>
          )}

          {activeTab === 'global' && (
            <div className="mx-auto max-w-5xl space-y-5">
              <div className="flex items-center justify-between">
                <div>
                  <h2 className="text-base font-semibold text-slate-900 dark:text-white">
                    Global Forced Displacement — 360° Live Snapshot
                  </h2>
                  <p className="text-xs text-slate-500 dark:text-slate-400">
                    Live data fetched by Rust directly from UNHCR, World Bank, UN OCHA FTS,
                    Eurostat, GDELT, and UN News feeds
                  </p>
                </div>
                <button
                  onClick={loadGlobal}
                  disabled={globalLoading}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:border-sky-500 hover:text-sky-600 disabled:opacity-50 dark:border-slate-800 dark:bg-slate-900 dark:text-slate-300 dark:hover:border-sky-500/60 dark:hover:text-sky-300"
                >
                  <RefreshCw className={`h-3.5 w-3.5 ${globalLoading ? 'animate-spin' : ''}`} />
                  Refresh
                </button>
              </div>

              {globalLoading && (
                <div className="flex items-center justify-center gap-2 rounded-2xl border border-slate-200 bg-white/80 py-20 text-xs text-slate-600 dark:border-slate-800 dark:bg-slate-900/50 dark:text-slate-300">
                  <Loader2 className="h-4 w-4 animate-spin text-sky-500 dark:text-sky-400" />
                  Querying live UNHCR, OCHA FTS &amp; UN News endpoints...
                </div>
              )}

              {globalError && !globalLoading && (
                <div className="rounded-2xl border border-rose-400/50 bg-rose-50 p-4 text-xs text-rose-800 dark:border-rose-500/40 dark:bg-rose-500/10 dark:text-rose-200">
                  {globalError}
                </div>
              )}

              {!globalLoading &&
                globalVisuals.map((block) => (
                  <VisualRenderer key={block.id} block={block} theme={theme} onPin={handlePin} />
                ))}
            </div>
          )}

          {activeTab === 'pinned' && (
            <div className="mx-auto max-w-5xl space-y-5">
              <div>
                <h2 className="text-base font-semibold text-slate-900 dark:text-white">
                  Pinned Briefing Board
                </h2>
                <p className="text-xs text-slate-500 dark:text-slate-400">
                  Charts, flow maps, tables, and player lists saved to your local SQLite workspace
                </p>
              </div>
              {pinned.length === 0 ? (
                <div className="flex flex-col items-center justify-center rounded-2xl border border-dashed border-slate-300 bg-white/70 py-20 text-center dark:border-slate-800 dark:bg-slate-900/30">
                  <Pin className="h-8 w-8 text-slate-400 dark:text-slate-600" />
                  <h3 className="mt-3 text-sm font-semibold text-slate-800 dark:text-slate-200">
                    No pinned visuals yet
                  </h3>
                  <p className="mt-1 max-w-sm text-xs text-slate-500 dark:text-slate-400">
                    Click the pin icon on any chart, movement map, table, or player card to build a
                    custom 360° briefing board.
                  </p>
                </div>
              ) : (
                pinned.map((rec) => (
                  <VisualRenderer
                    key={rec.id}
                    block={rec.visual}
                    theme={theme}
                    isPinnedView
                    onUnpin={() => handleUnpin(rec.id)}
                  />
                ))
              )}
            </div>
          )}
        </div>
      </main>

      <GlossaryModal open={glossaryOpen} onClose={() => setGlossaryOpen(false)} />
    </div>
  );
}

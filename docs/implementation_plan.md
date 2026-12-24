# Refugee360 — Implementation Plan

A conversational, 360° humanitarian intelligence platform built with a **Rust** backend and the **Gemini API**, turning official refugee, displacement, funding, and aid-actor datasets into interactive charts, movement maps, sortable tables, and cited briefings through a chat interface.

---

## 1. System Architecture

```mermaid
flowchart LR
    U["User Browser (Split-View UI)"] <-->|"REST + SSE Stream"| AX["Rust Backend (Axum + Tokio)"]

    subgraph Core["Rust Engine"]
        AX --> ORCH["Agent Orchestrator (Tool-Calling Loop)"]
        ORCH <-->|"HTTPS JSON"| GEM["Gemini API (Function Calling)"]
        ORCH --> TOOLS["Typed Humanitarian Tools"]
        TOOLS --> CACHE["SQLite Cache + Reference DB (sqlx)"]
    end

    subgraph Sources["Official Open Data APIs"]
        TOOLS --> UNHCR["UNHCR Population API v1 (No Key)"]
        TOOLS --> FTS["OCHA HPC / FTS API v1 (No Key)"]
        TOOLS --> CTX["ReliefWeb API v2 (Optional Appname) / RSS Feeds"]
    end
```

### Core Architectural Principle: Zero-Hallucination Data Pipeline
1. **Gemini never invents statistics.** It translates the user's question into typed tool calls, analyzes the structured tool results, writes the narrative summary, and selects visual layouts.
2. **Rust owns the data & visual payloads.** Every chart series, map corridor, KPI card, and table row is assembled directly from verified API responses (or SQLite-cached responses) with explicit **source, endpoint, and data-year citations**.
3. **Real-time streaming UX.** The Axum backend streams Server-Sent Events (SSE) so the user sees live progress (`Fetching UNHCR data...`), followed immediately by interactive visual blocks (charts/maps/tables) and the streamed narrative explanation.

---

## 2. Tech Stack

### Backend (Rust)
| Component | Crate / Choice | Purpose |
|---|---|---|
| HTTP & SSE Server | `axum` + `tokio` + `tower-http` | Async REST endpoints, SSE chat streaming, static asset serving |
| HTTP Client | `reqwest` (rustls) | Calling Gemini REST API & humanitarian APIs |
| Database & Cache | `sqlx` (SQLite) | Caching API responses (TTL), ISO3 country/region directory, chat history & pinned dashboards |
| Serialization | `serde` + `serde_json` | Strictly typed API responses, tool schemas, and UI visual block payloads |
| Live News Fallback | `quick-xml` / `rss` | Zero-key UNHCR & ReliefWeb RSS feeds when ReliefWeb v2 `appname` isn't configured |
| Observability & Config | `tracing`, `tracing-subscriber`, `dotenvy`, `chrono` | Structured logs, `.env` secrets (`GEMINI_API_KEY`, `GEMINI_MODEL`, optional `RELIEFWEB_APPNAME`) |

### AI Integration (Gemini REST API)
- Direct typed Rust client over `reqwest` targeting `https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent` (no brittle third-party wrapper dependencies).
- Configurable `GEMINI_MODEL` env var (defaulting to a fast tool-calling Flash model, easily swappable to Pro).
- Uses native **Function Calling** (`tools` + `functionDeclarations` + `functionCall`/`functionResponse` multi-turn loop) with parallel tool execution via `tokio::join!` / `futures::future::join_all`.

### Frontend (Split-View Chat + Visual Canvas)
- **Recommended**: Lightweight **React + TypeScript + Vite** SPA styled with **Tailwind CSS**, using **Apache ECharts** (one unified library covering line/bar/area charts, **Sankey diagrams**, and **world geo-arc movement maps**) plus a sortable/CSV-exportable table component.
  - Built into static assets and served directly by the Rust `axum` binary (can be embedded with `rust-embed` for single-binary deployment).
- *Alternative (if you want 100% pure Rust without Node/React)*: Axum + Askama templates + HTMX + ECharts JS loaded statically.

---

## 3. Data Sources & Connectors

| Pillar | Source | Base URL | Auth Needed? | What It Powers |
|---|---|---|---|---|
| **Stats, Trends & Corridors** | UNHCR Refugee Data Finder API v1 | `https://api.unhcr.org/population/v1/` | **None** | `/population/` (refugees, asylum-seekers, IDPs, stateless), `/demographics/` (age/sex), `/asylum-applications/`, `/asylum-decisions/`, `/solutions/` (resettlement/repatriation), `/unrwa/`, `/idmc/`, `/countries/`, `/regions/`, `/years/` |
| **Players & Funding** | OCHA HPC / FTS Public API v1 | `https://api.hpc.tools/v1/public/` | **None** | `/fts/flow` (donor → recipient funding flows), `/organization` (UN agencies, INGOs, NGOs), `/plan/year/{year}` (humanitarian response plans & funding gaps) |
| **Live Context & Reports** | ReliefWeb API v2 *(optional)* + Public RSS | `https://api.reliefweb.int/v2/` | Pre-approved `appname` for v2 API; **None** for RSS | Situation reports, active crises, and field updates explaining spikes in displacement |

> [!NOTE]
> ReliefWeb API v1 has been decommissioned, and v2 requires a pre-approved `appname` parameter (requests without one return HTTP 403). Designing the context connector to work out-of-the-box via public RSS feeds—and automatically upgrading to full ReliefWeb v2 search when `RELIEFWEB_APPNAME` is set—ensures zero blockers on day one.

---

## 4. Agent Tools & Generative UI Protocol

### Rust Tools Exposed to Gemini
1. `resolve_locations(query)` — Maps natural names ("Sudan", "Europe", "DRC", "Syria") to official UNHCR ISO3 / region codes using the local SQLite lookup table.
2. `get_population_stats(coo, coa, year_from, year_to, group_by)` — Time-series or cross-sectional stats for refugees, asylum-seekers, IDPs, stateless persons, and people in need of international protection.
3. `get_movement_corridors(coo, coa, year, limit)` — Origin → Asylum country pairs with coordinates (for flow maps and Sankey diagrams).
4. `get_demographics(coo, coa, year)` — Age and gender cohort breakdowns.
5. `get_asylum_and_solutions(coo, coa, year_from, year_to, metric)` — Asylum applications, recognition/rejection decisions, resettlement, and voluntary repatriation.
6. `get_funding_and_players(country_iso3, year, role)` — Top donor countries, recipient organizations (UNHCR, WFP, IOM, NGOs), total funded vs. appeal requirements via OCHA FTS.
7. `get_context_updates(country_or_crisis, limit)` — Latest humanitarian situation reports and news items (ReliefWeb v2 or RSS).

### Structured Visual Blocks (Emitted via SSE)
Each chat turn can emit zero or more typed `VisualBlock` JSON objects rendered in the interactive right-hand canvas (and inline summaries in chat):
- `kpi_strip`: 3–4 headline metrics (e.g., Total Refugees, YoY Change, Top Host Country, Funding Coverage %)
- `chart`: Line, bar, stacked bar, area, or pie/donut chart spec rendered by ECharts
- `sankey`: Origin → Host or Donor → Agency flow diagram
- `flow_map`: Interactive world map with directional arcs & bubble sizing from origin to host countries
- `table`: Sortable, filterable, CSV-exportable data table with formatted numbers
- `entity_list`: Player cards (UN agencies, NGOs, donors) with funding share and active regions
- `citations`: Exact API source, query parameters, and data year/freshness badge

---

## 5. Proposed Project Structure

```text
refugees/
├── Cargo.toml                  # Rust package / workspace config
├── .env.example                # GEMINI_API_KEY, GEMINI_MODEL, RELIEFWEB_APPNAME
├── migrations/
│   └── 0001_init.sql           # countries, api_cache, conversations, messages, pinned_views
├── src/
│   ├── main.rs                 # App bootstrap, DB migrations, Axum router
│   ├── config.rs               # Env loading & typed configuration
│   ├── error.rs                # Unified API error handling
│   ├── db/
│   │   ├── mod.rs              # SQLite pool & cache helpers
│   │   └── countries.rs        # ISO3/name/coordinate seed & fuzzy lookup
│   ├── connectors/
│   │   ├── mod.rs
│   │   ├── unhcr.rs            # UNHCR Population API v1 client
│   │   ├── fts.rs              # OCHA HPC / FTS API v1 client
│   │   └── context.rs          # ReliefWeb v2 + RSS fallback client
│   ├── ai/
│   │   ├── mod.rs
│   │   ├── gemini.rs           # Direct Gemini REST API client (generateContent + tools)
│   │   ├── prompts.rs          # System prompt (humanitarian definitions, citation rules)
│   │   └── orchestrator.rs     # Multi-step tool loop + VisualBlock builder
│   └── routes/
│       ├── mod.rs
│       ├── chat.rs             # POST /api/chat (SSE stream), GET /api/conversations
│       ├── overview.rs         # GET /api/overview (default global 360° landing dashboard)
│       └── export.rs           # CSV/JSON download helpers
└── web/                        # Frontend SPA (Vite + React + TS + Tailwind + ECharts)
    ├── package.json
    └── src/
        ├── App.tsx             # Split-view layout: Chat sidebar + Interactive Visual Canvas
        ├── components/
        │   ├── ChatPane.tsx    # Streaming messages, tool-status pills, suggested prompts
        │   ├── CanvasPane.tsx  # Tabs/grid for active charts, maps, tables & pinned views
        │   ├── ChartCard.tsx   # ECharts wrapper (bar/line/area/Sankey)
        │   ├── FlowMapCard.tsx # ECharts world geo-arc movement map
        │   ├── DataTable.tsx   # Sortable, searchable, CSV-exportable table
        │   └── GlossaryTip.tsx # Clear tooltips: Refugee vs. IDP vs. Asylum-Seeker
        └── lib/sse.ts          # Typed SSE stream parser
```

---

## 6. Phased Delivery Roadmap

### Phase 1 — Core Rust Engine & UNHCR Stats MVP
- Scaffold Rust (`axum` + `sqlx` SQLite) project with `.env` config and migrations.
- Seed ISO3 countries + centroid lat/lon coordinates (combining UNHCR `/countries/` with standard country centroids for map rendering).
- Implement `unhcr.rs` connector with SQLite response caching (24h TTL for historical years, shorter TTL for latest year).
- Implement `gemini.rs` REST client and `orchestrator.rs` tool-calling loop with SSE streaming.
- Build the split-screen web UI: default **Global 360° Snapshot** on load + Chat pane + dynamic **KPI cards, Line/Bar charts, and sortable CSV-exportable Tables** with source/year badges.

### Phase 2 — Movement Corridors & Visual Analytics
- Add `get_movement_corridors`, `get_demographics`, and `get_asylum_and_solutions` tools.
- Build **Interactive World Flow Map** (origin → destination arcs with hover stats & zoom) and **Sankey Flow Diagram** in ECharts.
- Support multi-country/multi-crisis comparisons (e.g., *"Compare Sudanese, Syrian, and Ukrainian displacement trends 2020–2025"*).

### Phase 3 — Players, Funding & Live Context
- Implement `fts.rs` connector against OCHA HPC/FTS Public API v1 (`/public/fts/flow`, `/public/organization`, `/public/plan`).
- Add Donor → Agency funding Sankey charts, Funding Gap progress bars, and **Player Profile cards**.
- Implement `context.rs` (zero-key UNHCR/ReliefWeb RSS feeds + optional ReliefWeb API v2 when `RELIEFWEB_APPNAME` is configured) so users can ask *"Why did displacement spike in X?"*.

### Phase 4 — 360° Workspace Polish
- Persistent conversation history in SQLite + ability to **Pin** any generated chart/table/map onto a custom briefing board.
- Built-in terminology helper (Refugee vs. Asylum-Seeker vs. IDP vs. Stateless) and one-click prompt starters.
- Single-binary release packaging (`rust-embed`) and `Dockerfile`.

---

## 7. Verification Plan

1. **Rust Unit Tests (`cargo test`)**:
   - Mocked JSON fixtures for UNHCR & OCHA FTS responses to verify parsing, aggregation, corridor calculation, and `VisualBlock` generation.
   - Country/region fuzzy resolver tests (e.g., `"Syria" -> "SYR"`, `"DRC" -> "COD"`, `"UK" -> "GBR"`).
   - Gemini function-call parsing and multi-turn response assembly tests.
2. **Live Connector Smoke Tests (`cargo test -- --ignored`)**:
   - Real HTTP calls to UNHCR `/population/` & `/countries/` and OCHA FTS `/public/fts/flow` to validate schemas against live endpoints.
3. **End-to-End Verification**:
   - Start Rust backend + frontend build (`npm run build && cargo run`), run representative natural-language queries across all 4 pillars (stats, movement corridors, players/funding, live context), and verify charts, flow map, tables, CSV export, and source citations render accurately without errors.

---

## 8. Quick Decisions Before We Build

1. **Frontend choice**: Are you happy with **Rust backend (`axum`) + lightweight React/TypeScript/ECharts frontend** (served by Rust as one app), or would you prefer **100% pure Rust (Axum + HTMX + ECharts JS)** with no Node/React build step?
2. **Starting scope**: Would you like me to build **Phase 1 + Phase 2** first (full UNHCR stats, charts, tables, and interactive world movement flow maps), and then layer in **Phase 3 (Players/Funding & Live Context)** right after?

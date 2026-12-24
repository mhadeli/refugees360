# Refugee360

A 360° humanitarian intelligence platform built with **Rust (Axum + SQLite)** and the **Gemini API**, providing conversational access to official refugee statistics, interactive movement corridors, humanitarian players & funding flows, sortable CSV-exportable tables, and live field briefs.

## Features
- **Zero-Hallucination Data Pipeline**: Gemini invokes typed Rust tools against live official humanitarian APIs; all charts, maps, KPI cards, and tables are generated directly from verified API payloads with source & period citations.
- **UNHCR Population API v1** *(no key required)*: Multi-year forced displacement trends (refugees, asylum-seekers, IDPs, OIP, stateless), top origin/host rankings, origin→asylum movement corridors, age/sex demographics, asylum applications & decisions, and durable solutions.
- **UN OCHA FTS Public API v1** *(no key required)*: Humanitarian funding flows, top donor governments, active UN agencies & NGOs ("players"), donor→agency Sankey diagrams, and Humanitarian Response Plan funding gaps.
- **Live Field Context**: Zero-key ReliefWeb & UNHCR RSS feeds out of the box, with automatic upgrade to **ReliefWeb API v2** when `RELIEFWEB_APPNAME` is configured.
- **Interactive Visual Canvas**: World arc flow maps, Sankey diagrams, stacked area/bar/line charts (Apache ECharts), sortable/filterable CSV-exportable tables, conversation history, pinned briefing board, and a built-in UNHCR terminology glossary.

## Quick Start

1. **Configure environment**:
   ```bash
   cp .env.example .env
   # Edit .env and set GEMINI_API_KEY=<your_key>
   ```

2. **Build the frontend**:
   ```bash
   cd web && npm install && npm run build && cd ..
   ```

3. **Run the Rust server**:
   ```bash
   cargo run
   ```

4. Open **http://127.0.0.1:3001** in your browser.

# Refugee360
** Experiment)**
A 360° humanitarian intelligence platform built with **Rust (Axum + SQLite)** and the **Gemini API**, providing conversational access to official refugee statistics, interactive movement corridors, humanitarian players & funding flows, host-country economic burden, monthly EU asylum trends, sortable CSV-exportable tables, and live global briefs.

## Integrated Data Sources
- **UNHCR Population API v1** *(no key)*: Multi-year forced displacement trends (refugees, asylum-seekers, IDPs, OIP, stateless), origin→asylum movement corridors, age/sex demographics, asylum applications & decisions, and durable solutions.
- **UNHCR `/unrwa/` & `/idmc/`** *(no key)*: UNRWA-mandate Palestine refugees (~6M) and IDMC conflict-induced internal displacement (73M+).
- **World Bank Indicators API v2** *(no key)*: Host-country total population (`SP.POP.TOTL`) and GDP per capita (`NY.GDP.PCAP.CD`) combined with UNHCR totals to compute **displaced people per 1,000 inhabitants**.
- **Eurostat Asylum Statistics API** *(no key)*: High-frequency **monthly** EU-27 and member-state first-time asylum applicants (`migr_asyappctzm`).
- **UN OCHA FTS Public API v1** *(no key)*: Humanitarian funding flows, top donor governments, active UN agencies & NGOs ("players"), donor→agency Sankey diagrams, and Humanitarian Response Plan funding gaps.
- **GDELT 2.0 DOC API & UN News RSS** *(no key)*: Real-time global media & border policy coverage alongside official UN News Migrants/Refugees & Humanitarian briefs.
- **Optional Upgrades via `.env`**:
  - `HDX_HAPI_EMAIL` → enables **UN OCHA HDX HAPI v2** (3W Operational Presence — active NGOs & UN agencies by province and humanitarian sector).
  - `RELIEFWEB_APPNAME` → upgrades context feeds to **OCHA ReliefWeb API v2**.

## Quick Start

1. **Configure environment**:
   ```bash
   cp .env.example .env
   # Edit .env and set GEMINI_API_KEY=<your_key>
   ```

2. **Build the frontend**:
   ```bash
   npm --prefix web install && npm --prefix web run build
   ```

3. **Run the Rust server**:
   ```bash
   cargo run
   ```

4. Open **http://127.0.0.1:3001** in your browser.

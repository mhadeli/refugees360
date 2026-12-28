# Refugee360

**Experiment. Not actively developed.**

Refugee360 is a chat app for official refugee data. You ask a question in plain language, and it answers with a short text, an interactive chart, map or table, and a link to the source.

It is built with Rust, React and the Gemini API.

> **Do not use the numbers in real work.** Some answers are wrong in ways I know about. See [Refugee360 known limitations](#refugee360-known-limitations).

## Contents

- [Refugee360 demo](#refugee360-demo)
- [Why I started Refugee360](#why-i-started-refugee360)
- [Why I stopped building Refugee360](#why-i-stopped-building-refugee360)
- [What Refugee360 does](#what-refugee360-does)
- [Refugee360 architecture](#refugee360-architecture)
- [Refugee360 data sources](#refugee360-data-sources)
- [How Refugee360 processes data](#how-refugee360-processes-data)
- [Getting started with Refugee360](#getting-started-with-refugee360)
- [Refugee360 project structure](#refugee360-project-structure)
- [Refugee360 known limitations](#refugee360-known-limitations)

## Refugee360 demo

<!-- Replace the line below with the recording. In GitHub's web editor, drag the .mp4 into this file and keep the link it creates on its own line. -->
_Recording coming soon._

## Why I started Refugee360

Information about refugees is public but scattered. Population figures, funding, asylum decisions and field reports sit in different APIs, PDFs, documents and dashboards, each with its own format and definitions.

I wanted one place where humanitarians could ask a question and get a clear, sourced answer without searching all of them. This version covers the API part of that goal. It does not read PDFs, documents or dashboards.

## Why I stopped building Refugee360

[GANNET](https://gannet.ai/), by Data Friendly Space, already does most of what I was aiming for. It answers questions from humanitarian documents and datasets, cites its sources, and publishes regular crisis reports.

### How I tested GANNET

On 27 December 2026 I asked GANNET five questions about displacement figures and compared the answers with official data where I could. I had set a limit in advance: if it answered at least four of the five well, I would stop.

GANNET has a normal mode and a "Deep Dive" mode that uses statistical datasets.

| Question | Result |
|---|---|
| How many Sudanese are in Egypt, and why do sources disagree? | **Good.** It separated people registered with UNHCR from people who crossed the border, and noted that the border figure was old. |
| How many people have returned to Sudan, and as of what date? | **Mostly right.** The number was correct, but it missed the cutoff date given in its own sources. |
| How many Sudanese refugees are there, excluding asylum-seekers and people displaced inside Sudan? | **Right in Deep Dive** (2,932,135, the same as the UNHCR API). Normal mode found no total. |
| Which page of which document says that? | **Failed.** It gave no page number. |
| How has UNHCR's figure for Chad changed since January? | **Good in Deep Dive.** It matched the source data and pointed out two conflicting figures. Normal mode had no January figure. |

Asked for an age pyramid of Sudanese refugees, Refugee360 had reported 15.55 million people. The UNHCR figure for refugees in the same year, 2025, is 2.82 million.

### What I concluded

GANNET got three right and a fourth nearly right. That is just under my limit, but it was right on the refugee count my app got wrong, and it covers far more sources. Building a smaller copy alone would not help humanitarians.

This was a small test, not a benchmark. I asked each question once per mode, and only two of them in Deep Dive. I could not open every document GANNET cited.

### A gap I found

I also asked what the Marassabré refugee site in Chad still needs. GANNET found too little evidence on shelter and health, but a [UNHCR assessment from July 2026](https://data.unhcr.org/en/documents/details/123976) gives exact figures for both. Needs by refugee site, taken from field PDFs, may be a more useful problem to work on, as a separate project.

## What Refugee360 does

- Answers questions about refugees, asylum-seekers, internally displaced people, asylum decisions, returns and humanitarian funding.
- Draws charts, population pyramids, treemaps, Sankey diagrams, world maps and tables.
- Shows a global overview and a movement map with a timeline.
- Exports charts as PNG and tables as CSV.
- Saves conversations and pinned visuals.

## Refugee360 architecture

```mermaid
flowchart LR
    User["Browser<br/>React + ECharts"] -->|question| API["Rust server<br/>Axum"]
    API -->|live updates| User
    API --> Orch["Orchestrator<br/>13 data tools"]
    Orch <-->|tool calls and results| Gemini["Gemini API"]
    Orch --> Conn["Source connectors"]
    Conn <--> DB[("SQLite<br/>cache, chats, pins")]
    Conn --> Src["Official APIs and feeds"]
```

| Part | Technology | Role |
|---|---|---|
| Frontend | React 19, TypeScript, Vite, Tailwind CSS, ECharts | Chat, charts, maps and tables |
| Server | Rust, Axum, Tokio | API, live streaming, and serving the frontend |
| Orchestrator | Rust | Runs the tools Gemini asks for and builds the visuals |
| AI model | Gemini (`gemini-3.5-flash-lite` by default) | Chooses tools and writes the text |
| Storage | SQLite through SQLx | Cached responses, country list, conversations and pinned visuals |

The original design is in [docs/implementation_plan.md](docs/implementation_plan.md). Parts of it were not built.

## Refugee360 data sources

| Source | Used for | Access | Cached for |
|---|---|---|---|
| [UNHCR Population API](https://www.unhcr.org/refugee-statistics/insights/explainers/forcibly-displaced-api.html) | Refugees, asylum-seekers, displacement, age and sex, asylum decisions, returns. Also serves UNRWA and IDMC figures. | No key | 6 hours, or 24 for older years |
| [World Bank Indicators API](https://datahelpdesk.worldbank.org/knowledgebase/topics/125589) | Population and GDP per person of host countries | No key | 24 hours |
| [Eurostat](https://ec.europa.eu/eurostat) | Monthly first-time asylum applications in the EU | No key | 6 hours |
| [OCHA Financial Tracking Service](https://fts.unocha.org/) | Humanitarian funding, donors and funding gaps | No key | 6 hours |
| [UN News](https://news.un.org/) RSS | Recent news | No key | 30 minutes |
| [GDELT](https://www.gdeltproject.org/) | Global media coverage. Not an official source. | No key, strict rate limit | 30 minutes |
| [HDX HAPI](https://hapi.humdata.org/) | Which organisations work where | Optional, needs an email | 6 hours |
| [ReliefWeb API](https://apidoc.reliefweb.int/) | Humanitarian reports. Replaces UN News when enabled. | Optional, needs an approved app name | 30 minutes |

Each organisation owns its data. Check its terms before reusing anything.

## How Refugee360 processes data

1. **Question.** The browser sends the question to `POST /api/chat`. The server adds up to 10 earlier messages from the conversation.
2. **Tool choice.** Gemini receives the question, the rules and a list of 13 tools, then picks which tools to call and with which country, year and chart type.
3. **Fetch.** The matching connector checks the SQLite cache. If there is no fresh copy, it calls the source API and saves the raw response.
4. **Clean.** Rust converts the response into typed records. It handles numbers sent as text, missing values, and UNHCR country codes that differ from ISO codes.
5. **Calculate.** Rust adds up, ranks and compares the records, for example displaced people per 1,000 inhabitants.
6. **Build the visual.** Rust creates the chart, map or table with its source, period and API link. The model does not write chart data.
7. **Write the answer.** Gemini receives the tool results and writes a short explanation. It can ask for more tools, up to five rounds in total.
8. **Show.** Progress, visuals and text are streamed to the browser with Server-Sent Events. The conversation is saved in SQLite.

If a source has no data for a request, the tool says so and the model is told not to replace it with something else.

## Getting started with Refugee360

You need [Rust](https://rustup.rs/) 1.85 or newer, [Node.js](https://nodejs.org/) 20 or newer, and a [Gemini API key](https://aistudio.google.com/apikey).

```bash
# 1. Configure
cp .env.example .env        # then set GEMINI_API_KEY in .env

# 2. Build the frontend
npm --prefix web install
npm --prefix web run build

# 3. Run the server
cargo run
```

Open <http://127.0.0.1:3001>.

For frontend development, keep the server running and start `npm --prefix web run dev`. It opens on port 5173 and forwards API calls to the server.

### Configuration

| Variable | Required | Purpose |
|---|---|---|
| `GEMINI_API_KEY` | For chat | Gemini access |
| `GEMINI_MODEL` | No | Model name |
| `RELIEFWEB_APPNAME` | No | Turns on ReliefWeb reports |
| `HDX_HAPI_EMAIL` | No | Turns on HDX HAPI |
| `HOST`, `PORT` | No | Server address, `127.0.0.1:3001` by default |
| `DATABASE_URL` | No | SQLite file location |
| `RUST_LOG` | No | Log level |

### Tests

```bash
cargo test
```

## Refugee360 project structure

```text
src/
  ai/            Gemini client, system prompt, tools and visual building
  connectors/    One client per data source
  db/            SQLite cache, conversations and country list
  routes/        HTTP endpoints
web/src/         React app: chat, charts, maps and tables
migrations/      Database schema
docs/            Original implementation plan
```

## Refugee360 known limitations

### Accuracy

- **Age and sex data mixes groups.** The pyramid adds refugees to internally displaced people, returnees and others, which caused the 15.55 million figure above. UNHCR's `ptype_show=true` option separates the groups, but the app does not use it yet.
- **Child percentages are too low.** People of unknown age are counted in the total.
- **Host-country rankings mix categories.** They combine refugees, asylum-seekers and other people in need of protection. This puts the United States first, although Germany hosts the most refugees in UNHCR's 2026 data.
- **Part-year data has no warning.** UNHCR's 2026 figures stop mid-year, so yearly totals such as asylum applications appear to collapse.
- **The text is not checked.** The model is told to use only tool results, but no code verifies the numbers it writes.
- **Some questions get no real answer.** After five tool rounds the app shows a generic message. This happened in 5 of my 19 saved answers.

### Coverage

- It reads APIs and news feeds only, not PDFs, documents or dashboards.
- ReliefWeb reports are cut to the first 220 characters.
- Eurostat, GDELT, HDX HAPI and ReliefWeb have had little testing inside the app.

### Security

- **Run it on your own computer only.** There is no login or rate limit. Anyone who can reach the server can read or delete all conversations and use your Gemini key.

### Testing

- There are 10 unit tests, mostly for parsing and formatting. Nothing tests whether answers are correct.

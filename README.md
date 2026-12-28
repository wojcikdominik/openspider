<p align="center"><img src="assets/brand/openspider-mark.svg" width="160" alt="OpenSpider logo"></p>

<h1 align="center">OpenSpider</h1>

<p align="center"><b>The crawler for the agentic era.</b><br>
Open-source website crawler and technical SEO auditor – built for AI agents and humans alike.</p>

<p align="center">
  <a href="https://github.com/wojcikdominik/openspider/actions/workflows/ci.yml"><img src="https://github.com/wojcikdominik/openspider/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License: Apache-2.0"></a>
  <img src="https://img.shields.io/badge/platforms-macOS%20(Apple%20Silicon%20%26%20Intel)%20%7C%20Windows-lightgrey.svg" alt="Platforms">
  <img src="https://img.shields.io/badge/core-Rust-orange.svg" alt="Rust">
  <img src="https://img.shields.io/badge/MCP-native-8A2BE2.svg" alt="MCP native">
  <a href="https://github.com/wojcikdominik/openspider/releases/latest"><img src="https://img.shields.io/github/v/release/wojcikdominik/openspider?label=stable" alt="Latest stable release"></a>
</p>

<p align="center">
  <a href="https://openspider.de">Website</a> ·
  <a href="docs/ARCHITECTURE.md">Architecture</a> ·
  <a href="docs/spec">Specification</a> ·
  <a href="#roadmap">Roadmap</a>
</p>

<p align="center">
  <img src="assets/screenshots/hero-light-dark.jpg" width="900" alt="OpenSpider desktop app after crawling a website: overview with crawl totals, status distribution and top issues, shown in light and dark mode">
</p>

<p align="center">
  <b>Latest release:</b>
  <a href="https://github.com/wojcikdominik/openspider/releases/latest/download/OpenSpider-macOS.dmg"><b>⬇ Download for macOS</b></a> (13+, Apple Silicon &amp; Intel) ·
  <a href="https://github.com/wojcikdominik/openspider/releases/latest/download/OpenSpider-Windows-Setup.exe"><b>⬇ Download for Windows</b></a> (10/11, x64)<br>
  <a href="https://github.com/wojcikdominik/openspider/releases/latest">All files and release notes</a>
</p>

---

OpenSpider crawls websites the way a search engine does and finds the technical SEO problems that cost rankings: broken links, redirect chains, canonical and hreflang errors, indexability conflicts, duplicates, thin content and much more.

What makes it different: **AI agents are first-class users.** A built-in MCP server lets Claude, Codex, Cursor and other agents start crawls, ask precise questions about the results and work through the issues. By default an agent can only read; starting crawls, writing files or using paid services has to be enabled explicitly. And every crawl is an open SQLite file, so your data never gets locked into a proprietary format. Since 1.1 you can also let an AI model of your choice classify pages and draft titles and meta descriptions – with your own key, your consent and a fixed budget. If you connect your own accounts, OpenSpider also adds data from Google Search Console, Google Analytics 4, PageSpeed Insights and link data providers to the crawled URLs.

## What's new

**1.1.3** (25 December 2026): "Remove" and "Re-crawl" act on exactly the selected pages, AI suggestions cover all selected pages, content of crawled pages no longer gets into the instruction to the AI, and the size of CSS, JavaScript, PDF and other files is shown with the default settings.

**1.1.2** (23 December 2026): requests to AI providers no longer follow redirects, crawls started over MCP block further private address ranges, and pages on localhost or in the local network render with their scripts and styles.

**1.1.1** (13 December 2026): fixes for problems reported right after 1.1.0 – outdated numbers in "Overview" and the sidebar during a running crawl, the notice when a server throttles the crawl, several points in the sidebar and the table, the page type of homepages and the message after an export.

**1.1.0** (9 December 2026): the AI core – connect your own account for Anthropic, OpenAI or OpenRouter, or a local Ollama server. AI questions classify the pages of a crawl, AI suggestions propose titles and meta descriptions for review, and the new "AI Search" tab checks AI crawler access in robots.txt and your llms.txt. Nothing is sent to a provider without your consent, and a hard budget per crawl limits the cost.

Full list: [openspider.de/en/changelog](https://openspider.de/en/changelog/) · [GitHub Releases](https://github.com/wojcikdominik/openspider/releases)

## Why OpenSpider?

| | |
|---|---|
| 🤖 **Agent-native** | Built-in MCP server (STDIO and authenticated local HTTP). Tools are grouped into `read`, `crawl`, `write` and `cost` classes – only `read` is enabled by default. Tool results mark crawled content as untrusted data, separate from OpenSpider's own text. This lowers the risk of prompt injection but cannot rule it out. |
| 🧠 **AI with your own account** | Anthropic, OpenAI, OpenRouter or a local Ollama server. OpenSpider shows which fields are sent and asks for consent first, replaces e-mail addresses, phone numbers and IBANs by default, and stops at the budget you set. One switch turns all AI features off. |
| 🐘 **Built for large sites** | Crawl data goes to disk as it arrives, and an interrupted crawl can be resumed from its file. Memory use grows with the size of the crawl; see the measurements under [Performance](#performance). |
| 📂 **Open data** | One plain SQLite file per crawl (`.ospider`). Query it with SQL, Python, DuckDB, Excel or any BI tool – no export step needed. |
| 🔍 **Technical SEO checks** | Status codes, redirects, canonicals, hreflang, directives, robots.txt, sitemaps, exact duplicates, content, images, links, pagination and security headers – with filters, issue explanations, reports and exports (CSV/XLSX). JavaScript rendering, structured data and near duplicates are available too, but you have to switch them on. Server log files are not analysed. |
| 📈 **Search and performance data** | Google Search Console, Google Analytics 4, PageSpeed Insights with Core Web Vitals, and link metrics next to your crawled URLs, [with your own accounts](#google-data-pagespeed-and-link-metrics). |
| 🆓 **Free and open source** | Apache-2.0. No license key and no license-based URL limit; the default maximum of 5 million URLs per crawl can be changed. Headless CLI (for example for CI/CD pipelines) and scheduled crawls included. |
| ⚡ **Native and fast** | Rust core, Tauri desktop app, small installers for macOS (Apple Silicon & Intel) and Windows. |

## Screenshots

<table>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/dashboard-dark.jpg">
        <img src="assets/screenshots/dashboard-light.jpg" alt="Overview after a crawl: totals, status distribution and top issues">
      </picture>
      <p align="center"><b>Overview</b> – totals, status codes and the most important issues at a glance</p>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="assets/screenshots/urls-dark.jpg">
        <img src="assets/screenshots/urls-light.jpg" alt="URL table filtered to HTML pages with the SERP snippet preview of the selected page">
      </picture>
      <p align="center"><b>URL table and details</b> – filters, columns and a SERP snippet preview per page</p>
    </td>
  </tr>
</table>

<sub>Screenshots: OpenSpider 1.0.0-beta.1 on macOS, crawling <a href="https://caloone.de">caloone.de</a> (4,674 URLs in 46 seconds). The images follow your GitHub light/dark theme.</sub>

## Performance

Measured on 4 November 2026 on a Mac mini (Apple M2, 16 GB) with the released OpenSpider 1.0.0-beta.2 CLI, a synthetic local test site (30 links per page) and default settings. Time runs from start until the crawl is saved and the internal URL table is exported; memory is the peak resident set size (RSS).

**Crawling**

| Crawl | Time (median of 3) | Throughput | Peak memory |
|---|---|---|---|
| 100,000 URLs | **48 s** | ~2,080 URLs/s | **0.85 GB** |
| 1,000,000 URLs | **12 min 51 s** | ~1,300 URLs/s | **~1.05 GB** |

Crash safety: 10 of 10 hard kills during a crawl resumed cleanly from the crawl file (development build, October 2026).

**Side by side with a widely used commercial desktop SEO crawler** – same machine, same local test site with 100,000 URLs, both with default settings (5 threads), crawl saved and the internal URL table exported:

| | OpenSpider 1.0.0-beta.2 | Commercial crawler |
|---|---|---|
| Total time | **48 s** | 333 s |
| Peak memory | **0.85 GB** | 2.28 GB |

About 7× faster with roughly a third of the memory. A local test site has no network latency, so on real websites politeness limits and server response times narrow the gap. You can reproduce the OpenSpider side with the released CLI and the test site in `crates/os-testsite` (`os-testsite synthetic:n=100000,links=30`).

**Working with the results – 5,000,000 URLs in one crawl file** (development build, October 2026)

| Operation | Measured | Budget |
|---|---|---|
| Fetch a page of 200 rows × 20 columns | **0.7 ms** | ≤ 30 ms |
| Switch filter (cached) | **36 ms** | ≤ 200 ms |
| Reverse sort order | **35–42 ms** | ≤ 200 ms |
| Search as a filter | **53 ms** | ≤ 1 s |
| Scroll the table (desktop app grid) | **~60 fps**, no frame over 50 ms | ≥ 55 fps |

Memory for an open view over 5 million rows stays around 60 MB. The table never loads the whole crawl – it streams the visible window from the crawl file.

## Installation

Download one file; the links always point to the latest stable release:

| System | Download |
|---|---|
| macOS 13+ (Apple Silicon and Intel) | [OpenSpider-macOS.dmg](https://github.com/wojcikdominik/openspider/releases/latest/download/OpenSpider-macOS.dmg) (universal DMG) |
| Windows 10 1809+ / 11 (x64, also Windows on ARM via emulation) | [OpenSpider-Windows-Setup.exe](https://github.com/wojcikdominik/openspider/releases/latest/download/OpenSpider-Windows-Setup.exe) (per-user setup) |

The [latest release](https://github.com/wojcikdominik/openspider/releases/latest) lists the same installers
under their versioned names (`OpenSpider_<version>_universal.dmg`, `OpenSpider_<version>_x64-setup.exe`)
plus the files for automatic updates, the CLI, managed installs (MSI) and checksums (`SHA256SUMS`,
which also covers the two versionless copies).
Linux x86_64 with glibc supports the core and CLI only; Linux desktop,
.deb/.rpm and arm64 releases remain unsupported.
Check a download against `SHA256SUMS` before opening it (commands on the [download page](https://openspider.de/en/download/#sha256)).
The macOS app is signed and notarized; on first launch Gatekeeper asks once, and Windows SmartScreen may warn while the
signing certificate is new (see the user guide for what to check).
Installed versions receive new stable versions as a normal update. To get new features earlier, choose the update channel
"Beta" under Settings → Updates.

**Packages.** The Homebrew tap `wojcikdominik/homebrew-openspider` provides the cask `openspider` for macOS.
Homebrew loads casks from third-party taps only after you trust the tap explicitly:

```sh
brew tap wojcikdominik/openspider
brew trust wojcikdominik/openspider
brew install --cask wojcikdominik/openspider/openspider
```

The cask installs the same signed DMG as the download. The app updates itself afterwards, so an upgrade through
Homebrew needs `brew upgrade --cask --greedy wojcikdominik/openspider/openspider`.
winget is planned; until then use the Windows installers above.

**JavaScript rendering.** Chromium is not part of the installer. On request the app downloads a verified Chromium
(Configuration → Spider → Rendering, about 200 MB, SHA-256 check); an installed Chrome works as well.

**Docker (self-hosted server).** A [Dockerfile](packaging/docker/Dockerfile) builds a container image with the Linux CLI that covers crawls, exports,
scheduled runs (cron on the host) and MCP over STDIO. It has no web interface: results are files
and `.ospider` crawl files that you open in the desktop app. The image runs as UID/GID 10001,
uses `/data` as output folder and `/config` (`OPENSPIDER_HOME`) for crawl management; keep
`/config` to compare with the previous crawl. There is no public image: build it yourself from
[`packaging/docker`](packaging/docker/Dockerfile) at the release tag, with the archive checksum from `SHA256SUMS`
of the same release.

```sh
docker build -t openspider:<version> --build-arg OPENSPIDER_VERSION=<version> \
  --build-arg OPENSPIDER_SHA256=<sha256 of openspider_<version>_linux-x86_64.tar.gz> packaging/docker
docker run --rm -v "$PWD/data:/data" -v "$PWD/config:/config" openspider:<version> \
  --headless --crawl https://example.com --export-tabs "Internal:All" \
  --save-crawl --output-folder /data
```

On Linux create `data` and `config` for UID 10001 first or add `--user "$(id -u):$(id -g)"`.
Comparison runs, cron and MCP configurations for Claude Code, Codex and Cursor: see the user guide,
section [Docker](https://openspider.de/en/manual/#docker).

The [German user guide](https://openspider.de/handbuch/) and
[English user guide](https://openspider.de/en/manual/) cover DMG, NSIS and silent MSI
installation, Gatekeeper/SmartScreen, Chromium, CLI/MCP, scheduling, updates and uninstalling.
Automatic update checks send only version, OS and architecture to GitHub Releases
(which sees the connection IP), without telemetry or crawl data. Disable them in
Settings → Updates or with `OPENSPIDER_DISABLE_UPDATE_CHECK=1`. After an update the app shows once what is new.

## Documentation

- [Benutzerhandbuch (Deutsch)](https://openspider.de/handbuch/)
- [User guide (English)](https://openspider.de/en/manual/)
- [Download and checksums](https://openspider.de/en/download/) ([Deutsch](https://openspider.de/download/)) and the [FAQ](https://openspider.de/en/faq/) ([Deutsch](https://openspider.de/faq/))
- [Feedback form](https://openspider.de/en/beta/) ([Deutsch](https://openspider.de/beta/)) — or open a [GitHub issue](https://github.com/wojcikdominik/openspider/issues/new/choose).

### Build the CLI from source

```bash
git clone https://github.com/wojcikdominik/openspider.git
cd openspider
cargo build --release -p os-cli          # binary: target/release/openspider
```

**Crawl a site and export results**

```bash
openspider --crawl https://example.com --headless \
  --output-folder ./out --export-tabs "Internal:All" --save-crawl
```

**Crawl a list of URLs or a sitemap**

```bash
openspider --crawl-list https://example.com/sitemap.xml --headless --output-folder ./out
```

**Work with saved crawls**

```bash
openspider --list-crawls --json
openspider --load-crawl <crawl-id> --headless --output-folder ./out --export-tabs "Internal:HTML"
openspider --help export-tabs            # all valid tab:filter names
```

## Google data, PageSpeed and link metrics

These sources are optional. Connect them under **Configuration → API Access**; without a connection OpenSpider does not query them. Keys and tokens are stored in the system keychain.

| Source | What you get per URL | What you need |
|---|---|---|
| Google Search Console | Clicks, impressions, CTR, position; optionally URL Inspection details | A Google account with access to the property and your own OAuth client ID from a Google Cloud project |
| Google Analytics 4 | For example sessions, engagement rate, views, key events and revenue | Same as Search Console |
| PageSpeed Insights | Lighthouse values and field data for Core Web Vitals (CrUX) | Your own free Google API key |
| Local Lighthouse | Lighthouse values, no field data | Lighthouse and Chrome installed on your computer, no key |
| Link metrics | For example backlinks and referring domains, depending on the provider | Your own API access with a supported link data provider |

OpenSpider does not ship a shared Google client ID yet, so Google sign-in needs your own. Setup: [user guide](https://openspider.de/en/manual/#integrations).

## Use it from your AI agent

The desktop app connects Claude Desktop, Claude Code, Codex and Cursor with one click (menu **MCP**). It backs up the client's config file, adds only its own `openspider` entry and saves your permission settings in the same step. On a server or without the app, the CLI prints a ready-to-paste configuration:

```bash
openspider mcp --print-config claude-code     # also: claude-desktop, codex, cursor
```

Agents can only read by default. Starting crawls requires the permission **Agent may start crawls** in the connect dialog (or `--allow read,crawl` on the CLI); tools that write files or use paid services have to be enabled separately.

Then just ask your agent, for example:

> *“List my OpenSpider crawls, show the overview of the latest one and explain the five most important issues with example URLs.”*

Read tools: `list_crawls`, `crawl_overview`, `list_issues`, `query_urls`, `url_details`, `url_content`, `url_screenshot`, `compare_crawls`, `list_catalog` and `sql_query` (read-only SQL). With the crawl permission an agent can also use `start_crawl`, `crawl_status`, `pause_crawl`, `resume_crawl` and `stop_crawl`. For Claude there is also a plugin with skills for audits, issue triage, crawl comparisons and crawl monitoring plus the slash commands `/openspider:openspider-audit`, `/openspider:openspider-compare` and `/openspider:openspider-issues`; see the [plugin README](integrations/claude-plugin/README.md) for installation and for what the plugin runs, reads and sends.

## Your crawl is a database

```bash
sqlite3 example.ospider \
  "SELECT address, status_code, title_1 FROM urls
   WHERE is_internal = 1 AND status_code >= 400
   ORDER BY address LIMIT 20;"
```

The file format is documented and versioned, so scripts and dashboards keep working across releases.

## How it works

```mermaid
flowchart LR
    A[Frontier &amp; robots.txt] --> B[Fetch<br/>HTTP · TLS]
    B --> C[Parse<br/>HTML · headers · sitemaps]
    C --> R[Render<br/>headless Chromium · JavaScript]
    C --> D[(SQLite crawl file<br/>.ospider)]
    R --> D
    D --> E[Analyze<br/>filters · issues · reports]
    E --> F[Desktop app]
    E --> G[CLI &amp; exports]
    E --> H[MCP server<br/>for AI agents]
```

A Cargo workspace of focused crates (`os-fetch`, `os-parse`, `os-render`, `os-store`, `os-engine`, `os-analyze`, `os-export`, `os-mcp`, `os-cli`, …) with a Tauri v2 + React desktop app on top. Details: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Roadmap

| Milestone | Content | Status |
|---|---|---|
| **M1** | Crawl core, storage, CLI, MCP (read-only), core analyses | ✅ done |
| **M2** | Desktop app, analysis tabs, reports, JavaScript rendering, Google APIs, link metrics | ✅ done |
| **M3** | Signed installers, auto-update, public beta → **1.0** | ✅ done – 1.0.0 released on 20 November 2026 |
| **M4** | AI features: page classification, title and meta description suggestions, AI search checks (Anthropic, OpenAI, OpenRouter, Ollama) | 🚧 in progress – AI core released with 1.1.0 on 9 December 2026 |
| **M5** | External SEO data (keywords, backlinks, SERP, LLM mentions) | planned |

OpenSpider stays fully usable without any account. AI features work with your own API keys or local models; external data sources need your own access as well. More: [roadmap after 1.0](docs/plan/ROADMAP-nach-1.0.md).

## Contributing

Everyone is welcome to help: report bugs and request features via [Issues](https://github.com/wojcikdominik/openspider/issues/new/choose), ask questions and share ideas in [Discussions](https://github.com/wojcikdominik/openspider/discussions), or send a pull request. Contributions follow a few simple rules: work from the specification in [`docs/spec`](docs/spec), reference spec IDs in tests, keep `fmt`/`clippy`/tests green before every commit, and use only permissively licensed dependencies.

## License

Apache-2.0 – see [LICENSE](LICENSE).

The OpenSpider name and logo (`assets/brand/`) are not covered by the Apache-2.0 license; please do not use them to brand forks or derived products without permission.

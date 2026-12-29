# MCP tool reference

This table mirrors `crates/os-mcp/src/tools/mod.rs::all()`. The validator checks names
and classes against that register. Live `tools/list` remains authoritative for schemas
and per-installation availability; disabled classes/tools are omitted.

| Tool | Class | Use |
| --- | --- | --- |
| `compare_crawls` | `read` | Compare saved crawls by tab/filter; change detection requires its available analysis. `changes=true` returns the Crawl Changes report (pages gone, new errors, new redirects and chains, changed canonicals, indexability changes), paginated; `change` selects one section. |
| `fetch_link_metrics` | `cost` | Estimate provider usage for saved-crawl URLs; execute only after explicit confirmation. |
| `list_crawls` | `read` | Discover saved crawl IDs, dates and states. |
| `crawl_overview` | `read` | Crawl counts, filter counts, top issues and analysis gaps. |
| `query_urls` | `read` | Paginated tab/filter rows, sorting and selected columns. |
| `url_details` | `read` | A URL's details, inlinks/outlinks, headers and directives. |
| `list_issues` | `read` | Issue priorities, counts, explanations, examples and query references. |
| `sql_query` | `read` | Bounded, read-only SQL when tab queries cannot answer the question. |
| `list_catalog` | `read` | Canonical tabs/filters, columns, reports, bulk exports and export formats. |
| `url_content` | `read` | Saved HTML, extracted text or Markdown of a crawled URL (untrusted data). |
| `url_screenshot` | `read` | Saved render screenshot of a URL as image content. |
| `diagnose_crawl` | `read` | Main causes of an incomplete or failing crawl with numbers, explanation, settings to change and query references. |
| `start_crawl` | `crawl` | Start a spider/list crawl with a saved profile and safe overrides. |
| `crawl_status` | `crawl` | Poll progress and completion for a crawl. |
| `pause_crawl` | `crawl` | Pause a running crawl so it can be resumed later; poll until the state is Paused. |
| `stop_crawl` | `crawl` | End a running or paused crawl for good; its data stays saved, but it can never be resumed. |
| `resume_crawl` | `crawl` | Resume a paused, interrupted or limit-ended crawl; stopped crawls are rejected. |
| `export` | `write` | Save a requested CSV/XLSX tab, bulk export or report, or page content as NDJSON. |

Crawl control errors with code `busy` (also in `structuredContent.error`) are retryable: a pause or
stop is still in progress, or the app is running another operation. Wait briefly and call again.

The `cost` class contains paid provider operations. `fetch_link_metrics` first returns
an estimate; executing it requires the same arguments with explicit confirmation. A server
started with `--read-only` exposes only `read`, including for existing saved crawls.
Otherwise `mcp.toml` or `--allow crawl,write` can enable more classes. The plugin invokes
`openspider mcp` with no permission overrides and inherits the operator's settings.

Examples below use `CRAWL_ID`/`PAGE_URL` returned by discovery, never guessed IDs:

```json
{"tool":"list_crawls","arguments":{}}
{"tool":"crawl_overview","arguments":{"crawl_id":"CRAWL_ID"}}
{"tool":"list_issues","arguments":{"crawl_id":"CRAWL_ID","lang":"de","limit":50}}
{"tool":"query_urls","arguments":{"crawl_id":"CRAWL_ID","tab":"Response Codes","filter":"Client Error (4xx)","limit":50}}
{"tool":"url_details","arguments":{"crawl_id":"CRAWL_ID","url":"PAGE_URL","sections":["inlinks","directives"],"limit":50}}
{"tool":"diagnose_crawl","arguments":{"crawl_id":"CRAWL_ID","lang":"en"}}
{"tool":"start_crawl","arguments":{"url":"https://example.com/","overrides":{"limits.max_urls":100,"limits.max_depth":3,"speed.max_urls_per_sec":2}}}
{"tool":"crawl_status","arguments":{"crawl_id":"CRAWL_ID"}}
```

Paginate with the returned `next_cursor` as `cursor` and keep all filters/sort parameters
unchanged. `url_details` returns a cursor for each link section; use `inlinks_cursor` and
`outlinks_cursor` when requesting both. `query_urls` returns `filter_state`; unavailable
analysis is a reason to report uncertainty. `list_issues` supports `lang: de|en`,
`priority: high|medium|low` and `type: issue|warning|opportunity`.

`diagnose_crawl` answers why a crawl is incomplete or has errors; it is available from OpenSpider 1.2.
`metrics.urls` is the number of affected URLs. If `query.exact` is `false`, the named filter also
contains other URLs (`total` rows); `sql` then lists exactly the affected ones through `sql_query`.
With `host`, pass the search text from the data block as `search` to `query_urls`. On a running
crawl the numbers are preliminary. Never advise ignoring robots.txt or working around access
blocks of a website without the permission of its operator.

## AI tools

These tools exist from OpenSpider 1.2 and only while the AI switch in OpenSpider's settings
is on. Use them only if live `tools/list` shows them; otherwise say that they are not
available and continue with the read tools.

| Tool | Class | Use |
| --- | --- | --- |
| `run_decisions` | `cost` | Answer the active AI questions of a saved crawl for its pages and images. |
| `suggest_metadata` | `cost` | Suggest titles, meta descriptions, H1 headings or image alt texts and check them against the length and duplicate rules. |
| `redirect_mapping` | `cost` | Map the pages of an old crawl to a new crawl for a relaunch; the mapping is stored in the new crawl. |
| `internal_link_suggestions` | `cost` | Suggest internal links with source sentence and anchor text; the crawl must contain embeddings. |

The first call returns a cost estimate and sends nothing. Show the user the estimate, the
provider and the scope, and repeat the same arguments with `confirm: true` only after the
user has agreed. A request for an audit is not an agreement to AI costs. If the answer says
that consent is missing, the user gives it in the OpenSpider app; it cannot be given through
MCP. Suggestions are drafts: OpenSpider does not change the website, so present them for
review. The crawl must not be running, and only one AI task runs per crawl.

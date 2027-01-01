# Audit workflows

## Technical audit or indexability

For a complete audit with a written report follow [audit-report.md](audit-report.md); for AI
search readiness follow [ai-search.md](ai-search.md). The steps below are the short form for
a focused technical or indexability question.

1. Discover the requested saved snapshot with `list_crawls`. For a new target use
   `start_crawl` only when the crawl class is available and the requested scope is clear;
   keep its returned ID and poll `crawl_status`. A read-only server can audit saved crawls.
2. Use `crawl_overview` for coverage, state and analysis gaps, then `list_issues` in the
   user's language. Iterate all pages if the request is exhaustive.
3. For each relevant issue, pass its returned `query.tab` and `query.filter` to
   `query_urls`. Inspect examples with `url_details`: directives, canonicals, status and
   inlinks explain why a page is excluded or inaccessible.
4. Return priority, count, concrete URL evidence, explanation, proposed fix and retest.
   Distinguish intended exclusions from defects; ask about intent if it changes the advice.

## Incomplete or failing crawl

1. Call `diagnose_crawl` if it is exposed; add `host` to look at one host only.
2. Explain the findings in the returned order with their numbers and name the suggested settings.
   An empty list means that no checked cause reached its threshold, not that every page is fine.
3. Verify with the returned `query` before you recommend a new crawl. Without the tool, use the
   `Response Codes` filters in `query_urls` and say that the causes are your own reading.

## Redirects and internal links

Use the relevant issue query, or `query_urls` on `Response Codes` with the live filter
names. Inspect the redirect target in `url_details` and follow targets to establish each
chain or loop. Bound traversal and keep a visited set; an uncrawled destination is unknown.
Use the URL's `inlinks` to locate source pages that should link directly to the final target.
Count chains by starting URL and distinguish chains, loops and unavailable targets.

For internal-link questions use `url_details` for inlinks/outlinks, their totals and
cursors. A page with no crawled inlinks is not proven orphaned from the entire web.
For hreflang use issue queries and reciprocal/canonical details; distinguish missing
return links from an extraction or scope gap.

## Two-crawl comparison

Resolve previous and current snapshots with `list_crawls`, confirming their order from
the request and dates. Use `compare_crawls` for the same tab/filter on both sides; with
`changes=true` it returns the change report (pages gone, new errors, new redirects and
chains, changed canonicals, indexability changes), paginated, and `change` selects one
section. Read `crawl_overview` of both crawls for configuration and coverage differences.
A host/path migration requires the user's mapping; do not silently match by basename.
Report previous/current counts, delta, added/resolved examples and configuration/coverage
differences. Equal counts can conceal different URLs.

If `compare_crawls` is not exposed, read both snapshots with `list_issues` and `query_urls`
(same tab/filter and columns) and match by URL, not local numeric URL IDs. State that
these are observed differences between snapshots; content changes require stored
evidence, and incomplete crawls do not establish a regression or resolution.

## Requested export

If the `write` class and `export` tool are exposed, read its live schema and preserve
the requested format, view/report and destination. Report the path returned by the tool.
On a destination or permission denial, explain it; do not widen allowed directories or
overwrite files to force the export. Without export access, provide an in-chat summary.

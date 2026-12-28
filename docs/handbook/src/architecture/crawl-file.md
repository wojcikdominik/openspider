# Crawl file

A crawl is a SQLite `.ospider` file. The [store](../../../../crates/os-store/src/lib.rs) owns opening, saving, migration and queries. [Storage profiles](../../../../crates/os-store/src/profile.rs) use WAL mode; active writes can therefore have SQLite sidecar files. Use the [file/open APIs](../../../../crates/os-store/src/open.rs) for supported save and copy behavior rather than copying an active main database alone.

## Identity and migration

The [schema registry](../../../../crates/os-store/src/schema.rs) currently defines `application_id = 0x4F535044` (OSPD), schema version **12**, and public read API version **1**. `PRAGMA user_version` records the schema version. Migrations run in order; add a new migration and registry entry instead of editing a migration already shipped.

| Migration | Purpose |
|---|---|
| [0001](../../../../crates/os-store/migrations/0001_init.sql) | Initial URLs, links, metadata, queue and related records |
| [0002](../../../../crates/os-store/migrations/0002_url_counters.sql) | Separate `url_counters` as the maintained source of link counters |
| [0003](../../../../crates/os-store/migrations/0003_m2.sql) | M2 records and embedded public `q_*` read views |
| [0004](../../../../crates/os-store/migrations/0004_w1.sql) | Further M2 records including discovery and analysis data |
| [0005](../../../../crates/os-store/migrations/0005_compact_ext.sql) | Compact extension-key storage while preserving the `url_ext` SQL view |
| [0006](../../../../crates/os-store/migrations/0006_ai.sql) | AI result, cache and input records |
| [0007](../../../../crates/os-store/migrations/0007_read_views.sql) | Read views `q_page_html` and `q_response_headers`, four manifest keys, `page_html.body_bytes`/`truncated` |
| [0008](../../../../crates/os-store/migrations/0008_private_targets.sql) | Manifest keys `private_targets` and `private_targets_exceptions` (target protection) |
| [0009](../../../../crates/os-store/migrations/0009_restrictions.sql) | Manifest keys for rejection counters and `restricted` (CRAWL-154); `url_flags` `body_truncated`/`links_capped` carried over |
| [0010](../../../../crates/os-store/migrations/0010_site_file_views.sql) | Read views `q_robots_files` and `q_sitemaps`, four more columns in `q_sitemap_urls`, `sitemaps.final_url` (OUT-277) |
| [0011](../../../../crates/os-store/migrations/0011_trap_evidence.sql) | Evidence table `trap_evidence` with read view `q_trap_evidence` (CRAWL-152/153), six manifest keys for external checks and resource limits (CRAWL-156/157) |

Internal tables are implementation details. In particular, do not infer current link counters from legacy columns on `urls`: read [counter code](../../../../crates/os-store/src/counters.rs) and [migration 0002](../../../../crates/os-store/migrations/0002_url_counters.sql).

## Public read interface

External scripts should use `q_manifest`, `q_config`, `q_urls`, `q_links`, `q_sitemap_urls` and `q_columns`, documented in [read_api.rs](../../../../crates/os-store/src/read_api.rs). These views live in the file and need standard SQLite, without OpenSpider collations or functions. Check `q_manifest` for format, completeness and read API version; use `q_columns` for self-description before selecting fields. Open external consumers read-only. See [OUT-233/234](../../../spec/06-output-ops.md) for the contract and [Linux read-API smoke](../../../../.github/workflows/linux-core.yml) for an independent consumer.

### Stored source and response headers (OUT-276)

From schema 7 two more views exist; a reader recognises them by the manifest key `html_stored` (if it is missing, the file is from an older version and has not been migrated, so both views are missing too). `read_api_version` stays 1.

- `q_page_html` (`url_id`, `address`, `encoding`, `compression`, `body_bytes`, `truncated`, `body`): one row per response with HTML content that was stored with "Store HTML", for any status code, internal or external, including error pages and redirects with an HTML body. `body` is the raw response body after removing the transfer encoding, never the rendered DOM. With `compression = 'zstd'` it is one self-contained standard zstd frame without a dictionary; frames written from schema 7 on name their content size in the frame header, frames from older versions do not, so decompress those as a stream with your own limit. `compression = 'none'` means raw bytes; reject any other value. `body_bytes` (uncompressed length) and `truncated` (`1` = cut at "Max page size") are `NULL` for rows stored by older versions. `encoding` is the WHATWG name OpenSpider used to read the page; it is a comparison value only.
- `q_response_headers` (`url_id`, `address`, `position`, `name`, `value`): one row per stored response header, names in lower case. Only rows with the same name are guaranteed to be in response order (`position`). Request headers never appear; `set-cookie` and `set-cookie2` are omitted; `authorization`, `proxy-authorization`, `cookie`, `x-api-key`, `api-key`, `x-auth-token` and `x-access-token` show `<redacted>`.
- Type rule: view columns are `INTEGER`, `REAL` or `TEXT`; the single exception is `q_page_html.body` with type `BLOB` (as listed in `q_columns.type`).
- New manifest keys: `html_stored` and `response_headers_stored` (`1`/`0` from the crawl configuration, `NULL` in a file migrated from an older version) tell "not stored" apart from "nothing for this URL"; `start_url_status_code` and `start_url_status` repeat the status of the start URL from `q_urls` (`NULL` in list mode and while the start URL is not processed).
- `q_urls.size_bytes` equals the column `Size (bytes)`. For resources other than HTML and images it is the value of `Content-Length`, whether or not HTTP headers are stored (extra fact `http.content_length`), and `0` only when the header is known to be missing. In files from versions before 1.2 without that information it is the number of transferred bytes, for a truncated response the stored size, otherwise `NULL`.
- In `q_urls`, `crawled = 1` means "finally processed", not "fetched"; `status_code = 0` means "no HTTP response" (the reason is in `status`), `NULL` while the URL is not processed. A URL was really fetched when `crawled = 1 AND status_code > 0`. The older descriptions of these two columns in `q_columns` are unchanged.
- Source and header values are untrusted content from other websites. Both views are excluded from the schema offered to the AI query, which rejects queries on them.

### Target protection (OUT-275)

From schema 8 the manifest has two more keys; `read_api_version` stays 1.

- `private_targets`: `block` if every run of this crawl (start, resume, add URLs, recrawl; CLI, MCP or app) refused private targets, otherwise `allow`. A run without the protection, or an MCP run with `allow_private_targets = true`, makes it `allow` for good.
- `private_targets_exceptions`: `1` if an allow list of private hostnames applied in at least one protected run, otherwise `0`. The hostnames themselves are never stored in the file.
- Both are written into `crawl_meta` when the file is created and at the start of every further run. A file migrated from an older version has `NULL` until its next run; that earlier run then counts as `allow`.
- A crawl with `private_targets = block` is only continued under protection: the CLI requires `--private-targets block` (or `OPENSPIDER_PRIVATE_TARGETS=block`) to resume it and otherwise exits with code 2; MCP resumes it protected regardless of `allow_private_targets`; the desktop app refuses "Resume", "Add URLs" and "Recrawl" with a notice. The engine itself rejects these paths when the fetcher does not report protection ([lifecycle.rs](../../../../crates/os-engine/src/lifecycle.rs)).

### Rejection counters (CRAWL-154)

From schema 9 the manifest has seventeen more keys; `read_api_version` and `manifest_version` stay 1.

- `queue_remaining`, `discarded_*`, `blocked_*`, `pages_truncated`, `pages_links_capped`, `hosts_given_up` and `trap_patterns` count distinct internal URLs (or patterns) that a limit, a guard or a block kept out of the crawl; `restricted` is `1` when one of the gap keys is above 0 (`blocked_robots`, `blocked_private_target` and `trap_patterns` do not count).
- The [store](../../../../crates/os-store/src/restrictions.rs) computes them from the file whenever the state becomes `Paused`, `Completed` or `Failed` and stores them in `crawl_meta`; the next `Running` removes them. `q_manifest` shows them as NULL while a crawl runs, and a file migrated from an older version has NULL until its next end or pause.
- `hosts_given_up` counts internal hosts the crawl gave up on because they stopped responding (CRAWL-149; event `host_abandoned` in `crawl_events`) and that still have URLs without a response; files last written by older versions have NULL. `discarded_pattern_cap` and `discarded_trap_guard` count URLs with the reasons `pattern_cap` and `trap_guard`, `trap_patterns` the distinct patterns in `q_trap_evidence` with `braked = 1`.
- Which of the three URL limits rejected a URL with reason `url_limit` is kept in the URL flag `url_limit` (`folder_depth`, `query_params`, `url_length`); truncated bodies and capped links are mirrored from `url_ext` into the flags `body_truncated` and `links_capped`.

### robots.txt and sitemap files (OUT-277)

From schema 10 two more views exist and `q_sitemap_urls` has four more columns at the end; `read_api_version` and `manifest_version` stay 1. There is no new manifest key: a reader recognises the views by their rows in `q_columns`.

- `q_robots_files` (`origin`, `robots_url`, `fetch_status`, `status_code`, `attempts`, `body`, `fetched_at`): one row per origin whose robots.txt the crawl checked, internal and external. `fetch_status` is `ok`, `not_found` (4xx except 429, or a redirect without a usable target), `unreachable` (5xx, 429 or no response) or `ignored`; `custom` appears when the crawl used a robots.txt from its own configuration instead of fetching one. `status_code` is the status after redirects and `NULL` without an HTTP response. `body` is the stored text (at most 500 KiB) and only present for a readable file.
- `q_sitemaps` (`sitemap_id`, `sitemap_url`, `final_url`, `kind`, `parent_sitemap_id`, `depth`, `found_via`, `status_code`, `error`, `entries`, `invalid_entries`, `size_bytes`): one row per processed sitemap file. `sitemap_url` is the requested address, `final_url` the address after redirects (equal without a redirect, `NULL` in rows written by an older version), `status_code` belongs to `final_url`. `kind` is `urlset`, `index` or `invalid`; a missing file is `invalid` with its status code. A child listed by two index files appears once, under the first. The raw sitemap content is not stored.
- `q_sitemap_urls` adds `sitemap_id` (refers to `q_sitemaps`), `loc_raw` (the `<loc>` value as written in the file, trimmed), `changefreq` (lower case) and `priority`.
- robots.txt content is untrusted content from other websites. `q_robots_files` is excluded from the schema offered to the AI query, like `q_page_html`; `q_sitemaps` is not.

### Trap evidence, external checks and resource limits (CRAWL-152, 153, 156, 157)

From schema 11 there is one more view and the manifest has six more keys; `read_api_version` and `manifest_version` stay 1. All limits are off by default; without them the evidence view stays empty. The [pattern cap](../../../../crates/os-engine/src/pattern_guard.rs) and the [trap guard](../../../../crates/os-engine/src/trap_guard.rs) are active when `limits.max_urls_per_pattern` or `trap_guard.enabled` is set.

- `q_trap_evidence` (`signal`, `pattern`, `braked`, `admitted`, `rejected`, `detail`, `examples`, `first_seen_at`): one row per signal and pattern. `signal` is `cap` (pattern cap), `repeat`, `depth`, `params`, `content` or `level` (trap guard); `braked` is 0 only for `level`. `detail` is a JSON object, `examples` a JSON list of up to five addresses.
- Keys in `detail`: `cap` has `counter_name` and `numeric_pair`; `repeat` has `block_length`; `depth` has `path_segments`, the deepest path seen; `params` has `param_sets`, the number of name sets at the threshold; `content` has `pages`, `same_pages`, `share` (percent, rounded down) and `hash` at the moment the pattern was locked; `level` has `depth`, `pages`, `previous_pages`, `pattern_pages` and `share`.
- For `repeat`, `depth` and `params`, `admitted` counts only URLs that can carry the signal; for `params` these are the URLs of the path stem that keep at least two parameter names once paging names (`page`, `p`, `paged`, `seite`, `pg`, `offset`, `start`) are removed. Resuming rebuilds all counters from the file, so a pause or a crash does not reset a limit.
- `content` compares only pages with at least ten words in the content area. `hash` is the MD5 of the source; with JavaScript rendering it is a 128-bit FNV-1a hash of the rendered text of the content area, and pages the browser could not load are not compared. The counted hash is kept per page in `url_flags` (`trap_content_hash`) so that a resumed crawl can continue.
- `rejected` is computed from the file: it counts URLs linked to the evidence (URL flag `trap_evidence` with the evidence ID) that are still `discovered` with reason `pattern_cap` or `trap_guard`. A URL that is crawled later drops out. Evidence is written in the same transaction as the URLs it refers to.
- `external_urls_checked`, `external_urls_skipped`, `skipped_images`, `skipped_css`, `skipped_javascript` and `skipped_media` are written and cleared together with the rejection counters above and are NULL in the same cases. They never set `restricted`. They always describe the current content of the file: re-crawling or removing URLs updates them, so a skipped URL that is re-crawled moves from `external_urls_skipped` to `external_urls_checked`. `external_urls_checked` counts external URLs with an attempted request, including URLs of the crawled host outside the start folder (they are stored with `is_internal = 1` and carry the flag `external_check` without a value in `url_flags`; the value `resource` marks redirect targets of resources, which do not count here); URLs blocked by robots.txt or by the target guard and requests for robots.txt or sitemap files do not count.
- Patterns and examples contain addresses from other websites. `q_trap_evidence` is excluded from the schema offered to the AI query, like `q_page_html`.

### Prepared tables (schema 12)

Schema 12 adds empty tables and columns for features of release 1.2. They are internal storage and stay empty until the feature that fills them ships. No `q_` view changes, `read_api_version` stays 1.

[read_api_smoke.py](../../../../scripts/ci/read_api_smoke.py) shows a reader that checks the frame header without a zstd library and decompresses with `compression.zstd` (Python 3.14) or the `zstandard` package.

## Durability and derived data

[SqliteSink](../../../../crates/os-store/src/writer.rs) writes crawl batches; the [background checkpointer](../../../../crates/os-store/src/checkpointer.rs) handles WAL work. [Profiles](../../../../crates/os-store/src/profile.rs) trade cache and synchronization settings: Balanced uses 256 MiB cache, MinMemory 64 MiB, MaxSpeed a RAM-dependent cache with `synchronous=OFF` during crawling and `NORMAL` afterward. MaxSpeed changes durability during a run; it is not an alternate file format.

The frontier's [disk queue](../../../../crates/os-engine/src/queue_disk.rs) and [resume path](../../../../crates/os-store/src/resume.rs) support continuation. [View caches](../../../../crates/os-store/src/view_cache.rs) are derived data. Their presence must not become a prerequisite for interpreting primary crawl facts; see [view-session decision](../decisions/architecture.md#view-sessions).

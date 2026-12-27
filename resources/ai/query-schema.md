Database: SQLite 3, read-only. Only the views listed below can be read. There are no other tables, no PRAGMA and no ATTACH.

Conventions:

- One row of `q_urls` is one URL of the crawl, internal or external. `is_internal = 1` limits a query to the crawled website, `crawled = 1` to URLs that were requested.
- Flags are the integers 1 and 0. An unknown or not applicable value is NULL, never an empty text.
- Join `q_links.source_url_id` or `q_links.target_url_id` to `q_urls.url_id`. `q_links` can be large: filter it before joining.
- "column" and "view" of `q_columns` are keywords and need double quotes.
- Text comparison with `=` is case-sensitive, `LIKE` ignores the case of ASCII letters.

{{views}}

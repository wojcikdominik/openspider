---
title: Your crawl is a file
description: An OpenSpider crawl is a SQLite file. Five queries against our own website, with their results and the flaws they turned up.
date: 2026-12-28
slug: your-crawl-is-a-file
de: dein-crawl-ist-eine-datei
---

The two AI pages in our manual are among the longest texts on openspider.de. Four pages link to each of them, fewer than to any other page on the site. A lot of writing, and hardly a way in.

Nobody here ever designed a filter called “long text, few links”. Seven lines of SQL found it:

```sql
SELECT replace(address, 'https://openspider.de', '') AS page,
       unique_inlinks AS linked_from,
       word_count AS words
FROM q_urls
WHERE is_internal = 1 AND word_count > 0
ORDER BY unique_inlinks, word_count DESC
LIMIT 5;
```

| page | linked_from | words |
|---|---|---|
| /en/manual/ki/ | 4 | 4582 |
| /handbuch/ki/ | 4 | 4134 |
| /en/beta/ | 9 | 1064 |
| /beta/ | 9 | 962 |
| /en/changelog/ | 11 | 6195 |

That works because a crawl in OpenSpider is a file. Its name ends in `.ospider`, it sits on your computer, and it is an ordinary SQLite database. Our crawl of openspider.de on 28 December takes up 831 KB. A filter answers the questions somebody thought of in advance. For all the others you need the data.

## Getting in

On a Mac, `sqlite3` is already there. For Windows it is a small download. Open the file for reading only:

```bash
sqlite3 -readonly my-crawl.ospider
```

Views whose names start with `q_` are meant for queries from outside. `q_urls` has one row per address, `q_links` one per link, with source, target and anchor text. These views are [documented](https://github.com/wojcikdominik/openspider/blob/main/docs/handbook/src/architecture/crawl-file.md) and stay stable. The file holds other tables too. Those belong to the program and may change with any version, so do not build on them.

The file itself tells you which columns exist and what they mean. Look at the view `q_columns`.

## First, check that the crawl finished

Before you tell anyone how many pages a website has, ask the file how the crawl ended:

```sql
SELECT key, value
FROM q_manifest
WHERE key IN ('start_url', 'completeness', 'urls_total');
```

| key | value |
|---|---|
| start_url | https://openspider.de/ |
| completeness | complete |
| urls_total | 44 |

`limited` means a limit ended the crawl, `stopped` means a person did. In either case the file cannot prove that a page does not exist. The crawler may simply not have got that far.

## Pages nobody has touched in a while

```sql
SELECT date(last_modified) AS modified, count(*) AS pages
FROM q_urls
WHERE is_internal = 1 AND word_count > 0
GROUP BY modified
ORDER BY modified;
```

| modified | pages |
|---|---|
| 2026-11-12 | 4 |
| 2026-11-20 | 8 |
| 2026-12-02 | 6 |
| 2026-12-25 | 2 |

The four oldest are the legal notice and the privacy policy, in two languages. Silence is good news there. The eight from 20 November are more interesting, because both home pages are among them, and several versions have come out since.

The query has a weakness. It believes the `Last-Modified` header, and many systems send the current time in it, or nothing at all. If every one of your pages comes back with today’s date, you have learned something about your server and nothing about your texts.

## What the website weighs

```sql
SELECT content_type, count(*) AS files, sum(transferred_bytes) AS bytes
FROM q_urls
WHERE is_internal = 1
GROUP BY content_type
ORDER BY bytes DESC;
```

| content_type | files | bytes |
|---|---|---|
| image/webp | 4 | 182852 |
| text/html; charset=utf-8 | 20 | 138573 |
| text/css; charset=utf-8 | 1 | 2634 |
| image/svg+xml | 1 | 651 |
| text/javascript; charset=utf-8 | 1 | 477 |

Four screenshots weigh more than all twenty pages together, even though one of those pages is a changelog of more than 6,000 words. Cutting text will not save us many bytes. List the single addresses, add `ORDER BY transferred_bytes DESC`, and you have the order in which cleaning up pays off.

## Links that take a detour

```sql
SELECT status_code, unique_inlinks AS linked_from, address
FROM q_urls
WHERE status_code >= 300 OR status_code = 0;
```

| status_code | linked_from | address |
|---|---|---|
| 302 | 4 | https://github.com/wojcikdominik/openspider/releases/latest |

One row, and we want it that way: the link always leads to the newest version. Keep the `0` in the condition. It stands for addresses that never answered, and a search for 404 alone misses exactly those.

## Without OpenSpider

You can copy the file to a computer that has never seen OpenSpider. Python has everything it takes:

```python
import sqlite3

crawl = sqlite3.connect("file:my-crawl.ospider?mode=ro", uri=True)
for (page,) in crawl.execute(
    "SELECT address FROM q_urls WHERE length(meta_description_1) > 155"
):
    print(page)
```

Five lines like these soon grow into a check that runs after every crawl and only speaks up when there is something to say.

Wait until the crawl has ended before you copy it. While it runs, SQLite writes part of the data to a second file next to it, and a copy of the main file alone would be incomplete. The finished file contains whatever the crawler saw. If that was a test system behind a password, think about who you send it to.

As of this article, by the way, the English one of those two manual pages has [one more link](/en/manual/ki/).

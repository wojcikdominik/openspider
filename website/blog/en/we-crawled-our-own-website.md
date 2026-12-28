---
title: We crawled our own website
description: OpenSpider flags overlong descriptions. openspider.de had four of them, and two arrived after the first warning.
date: 2026-12-28
slug: we-crawled-our-own-website
de: eigene-website-gecrawlt
---

On 9 December OpenSpider found two meta descriptions on openspider.de that were too long: the one on the German home page and the one on the English home page. We changed neither. Instead we published the AI manual, in German and in English, and each of the new pages brought another overlong description with it.

On 28 December we crawled again. Two had become four.

As a query against the crawl file it looks like this:

```sql
SELECT replace(address, 'https://openspider.de', '') AS page,
       length(meta_description_1) AS characters
FROM q_urls
WHERE length(meta_description_1) > 155
ORDER BY characters DESC;
```

| page | characters |
|---|---|
| /handbuch/ki/ | 182 |
| / | 177 |
| /en/ | 165 |
| /en/manual/ki/ | 160 |

So we write a program that flags overlong descriptions, run it on our own website, and then publish two more. The longest one sits on the very page that explains how to have fitting descriptions suggested to you.

## What the crawl saw

44 addresses. 27 are ours, and 20 of those are HTML pages. The other 17 lead to GitHub, most of them to single versions from our changelog. All 27 of ours answered with status 200, and the canonical of every HTML page points to the page itself.

It is a small website, and nothing on it is broken. What remains is small stuff that needs somebody to decide.

## What we are changing

The home pages have new descriptions. The old ones listed everything OpenSpider brings together and took 177 characters to do it in German, 165 in English. In a search result, both stopped before the last sentence was over. Now they say what the program does, what it costs and what it runs on, in 144 and 134 characters.

We are cutting the other two as well. With the AI manual, the cause is easy to find: the description is the table of contents with commas in between. That is what you write when the field comes last.

Then the headers. None of our 27 responses has a `Content-Security-Policy` or an `X-Frame-Options`. The first header tells the browser where a page may load scripts and other content from. The second controls whether other sites may put it in a frame. OpenSpider rates both as warnings with low priority, which is fair for a website without a login. We are adding the first one anyway, and its `frame-ancestors` rule takes care of the frames too.

## What we are leaving alone

Nine titles are shorter than 30 characters. One of them reads “Privacy | OpenSpider” and has 20. We could stretch it to “Privacy policy and data protection”, which would empty the filter and help nobody. People looking for a privacy policy look for the word privacy.

The download page has the same title in German and English:

```sql
SELECT lower(title_1) AS title, count(*) AS pages
FROM q_urls
WHERE title_1 IS NOT NULL
GROUP BY lower(title_1)
HAVING count(*) > 1;
```

| title | pages |
|---|---|
| download & installation \| openspider | 2 |

Strictly speaking, one of them has a capital I and the other does not. OpenSpider ignores that, and rightly so, because no human would notice it in a list of results. But the two pages point to each other through hreflang, and “Download & Installation” happens to be the right name in both languages. A duplicate title becomes a problem when two pages compete for the same search. These two share the work.

A single address in the crawl redirects: the link to the newest version on GitHub, with status 302. Normally our advice would be to link straight to the target. Here that would be wrong. The link is supposed to lead to whatever the newest version is, and at the time of the crawl that was 1.1.3. Had we written the target into the page, the link would be out of date with the next release.

And one near miss: our English legal notice has 204 words. Below 200, OpenSpider reports a page as having low content. One subordinate clause less in the disclaimer, and we would officially have too little content on the page nobody reads for fun.

## Why two became four

The first crawl named two addresses, and two addresses look like a small job for some other day. It did not say that the mistake slips past us whenever we publish. Only the second crawl showed that: 18 HTML pages on 9 December, 20 on 28 December, and both additions had a description that was too long.

That is why a second crawl is worth it, mostly for what it finds on new pages. An old page with an overlong description needs fixing once. Two new ones with the same mistake mean that the third will have it too, as long as nobody checks before publishing. OpenSpider can [compare two crawls](/en/manual/#deployment) and show you what has been added since the last one. It could do that on 9 December already.

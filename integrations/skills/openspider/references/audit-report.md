# Full audit with report

Goal: a report a site owner can act on in one sitting. Five to ten findings, ordered by
what they cost the site, each with a count, example URLs, a cause and a fix.

## Steps

1. **Crawl and coverage.** `list_crawls`, then `crawl_overview`. From the Summary section
   note start URL, date, state, URLs encountered and crawled, and whether a limit ended
   the crawl. A crawl that stopped at a limit or is Incomplete covers only part of the
   site; say so in the first paragraph. Note which areas have no numbers (rendering,
   structured data, sitemaps, analytics) so the report can list them as not measured.
2. **Issue list.** `list_issues` in the user's language (`lang` de or en). Read all pages
   if there are more than one. This is the candidate list.
3. **Triage.** Sort candidates into three groups before fetching details:
   - *Breaks access*: server and client errors on internal URLs, redirect loops and
     chains, pages blocked or set to noindex that look intended for search, canonicals
     pointing to non-indexable or different pages, broken hreflang.
   - *Weakens pages*: missing or duplicate titles and H1, thin or duplicate content,
     missing descriptions, deep or weakly linked pages, images without alt text.
   - *Hygiene*: security headers, URL form, title length, meta keywords.
   Work the first group fully, the second by size, the third only as a short list.
4. **Evidence per finding.** `query_urls` with the issue's `query.tab` and `query.filter`,
   plus the columns that explain it (for example Status Code, Indexability Status,
   Canonical Link Element, Crawl Depth, Inlinks). Then `url_details` for two or three
   URLs: `inlinks` tells where a broken or redirected URL is linked from, `directives`
   and `canonicals` tell why a page is not indexable.
5. **Find the pattern.** Look at the paths and inlink sources. If all affected URLs sit
   in one directory or are all linked from the same element, that is the cause; one fix
   covers them. `sql_query` helps when grouping by directory or template is needed and the
   tab queries cannot do it. Read the schema first: the resource openspider://schema, or
   if the client cannot read resources, select name and sql from the table sqlite_master.
6. **Sanity checks on the whole crawl.** Independent of the issue list, run one
   `query_urls` on tab Internal, filter HTML, with the columns Address, Status Code,
   Indexability, Indexability Status, Crawl Depth and Inlinks. It shows the share of
   non-indexable pages and their reasons, whether the start URL (depth 0) answers 200 or
   redirects, and pages that are deep or have very few inlinks. The Crawl Depth section of
   the overview gives the distribution. If the Summary shows more URLs found than crawled,
   say what was left out (external links are only checked, some file types may be
   switched off) when it matters for the conclusions.
7. **Write the report** in the user's language.

## Report structure

```
# Audit: <site>, crawl of <date>

**In short:** two or three sentences. Overall state, the most important problem, the
first thing to do.

**Basis:** crawl <name or id>, <n> URLs crawled of <m> found, state <state>, limits or
gaps that restrict the conclusions.

## Findings

### 1. <Finding as a statement, with the count>
- Affected: <count> URLs (<share>), for example <2-3 URLs>
- Cause: <what the details showed>
- Fix: <concrete action, where to change it>
- Check: <which filter should be empty after the next crawl>

### 2. ...

## Smaller points
One line each.

## Not measured
What the crawl did not collect, and what to switch on to get it.

## Next steps
Ordered list, at most five items.
```

Keep it short. Leave out findings with zero matches, leave out a section that would be
empty, and do not pad the list to reach a number. If nothing breaks access, say in the
first sentence that the site is technically healthy, list what was checked and found
clean, and present the rest as polish. Three real findings are better than ten padded
ones.

## Judgement calls

- A noindex, a robots block or a redirect can be intended. If intent decides whether it
  is a defect, state the observation and ask, or present it as "check whether intended".
- Duplicate titles or headings on language versions that are linked by hreflang are a
  weak signal, not a defect; say so.
- External errors (broken outbound links) are worth a line, not a top finding, unless
  there are many.
- Do not estimate traffic or ranking effects. Describe the mechanism instead: "these 40
  product pages cannot be indexed because ...".
- If the user asks for a file, use `export` when it is available and report the returned
  path; otherwise give the report in the chat.

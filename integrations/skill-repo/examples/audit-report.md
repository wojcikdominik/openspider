# Audit: openspider.de, crawl of 9 December 2026

**In short:** The site is technically healthy. All 25 internal URLs return 200, all 18 HTML pages can be indexed, every page has a self-referencing canonical and hreflang with no errors, and no page is more than two clicks from the start page. Nothing blocks search engines. What is left is on-page polish. Fix first: the seven titles under 30 characters, starting with the FAQ and the manual.

**Basis:** crawl `01a25a0f-3d2e-7b84-883e-f3098e2a002a` (start URL https://openspider.de/, OpenSpider 1.1.0), state Completed, ended because the queue was empty, no limits hit. 44 URLs found, 36 crawled (25 internal, 11 external). The crawl did not read the XML sitemap, did not render JavaScript and did not check structured data (see "Not measured").

## Findings

### 1. Seven page titles are shorter than 30 characters
- Affected: 7 of 18 HTML pages (39 %): https://openspider.de/faq/ ("Häufige Fragen | OpenSpider", 27 characters), https://openspider.de/handbuch/ (29), https://openspider.de/en/manual/ ("User guide | OpenSpider", 23). The others are the legal pages /impressum/, /datenschutz/, /en/legal/ and /en/privacy/.
- Cause: these titles are just the page name plus "| OpenSpider". The FAQ and the two manual pages are content pages people search for (the manual has 55 inlinks and about 3,400 to 3,600 words), but their titles do not say what they cover.
- Fix: add the topic to the title in the page template, for example "OpenSpider manual: install, crawl, MCP and export" or "FAQ: OpenSpider SEO crawler". Leave the legal pages as they are; short titles are fine there.
- Check: after the next crawl, Page Titles › Below 30 Characters should list only the four legal pages.

### 2. The German and English download pages share the same title and H1
- Affected: 2 pages, https://openspider.de/download/ and https://openspider.de/en/download/ (Page Titles › Duplicate and H1 › Duplicate).
- Cause: the German title "Download & Installation | OpenSpider" and the English one "Download & installation | OpenSpider" differ only in one capital letter. The pages are linked to each other with hreflang, so search engines can tell they are language versions. This is a weak signal, not a defect.
- Fix: optional. Use German wording on the German page (for example "Herunterladen und installieren | OpenSpider") so that each page has its own title and H1.
- Check: Page Titles › Duplicate and H1 › Duplicate are empty.

### 3. Both homepage meta descriptions are too long
- Affected: 2 pages, https://openspider.de/ and https://openspider.de/en/ (over 155 characters and over 985 pixels).
- Fix: cut both to about 150 characters and put the main message first, because the end will be cut off in search results.
- Check: Meta Description › Over 155 Characters is empty.

## Smaller points
- **Generic link text:** the German FAQ links to the manual with the anchor "Details", and https://openspider.de/en/faq/ is flagged for the same reason. Use descriptive text, such as the topic of the section the link points to.
- **Security headers:** none of the 25 internal responses sends Content-Security-Policy or X-Frame-Options. HSTS, X-Content-Type-Options and Referrer-Policy are present. This is a hardening task on the web server and does not affect search.
- **Logo alt text:** the logo https://openspider.de/assets/brand/openspider-mark.svg is shown on every page with an empty alt attribute, and on the homepage a second time with alt "OpenSpider Logo". If the logo sits next to the "OpenSpider" text link, the empty alt is correct (the image is decorative). Check whether that is intended.
- **`beta-feedback.js` content type:** this file is served as `text/javascript` and flagged as Bad Content Type. `text/javascript` is the standard type (RFC 9239, as OpenSpider's own explanation notes), so no action is needed.
- **`site.css?v=20261104`:** the only URL with a query parameter. It is a cache-busting version number, so no action is needed.

## Not measured
- **XML sitemap:** robots.txt declares https://openspider.de/sitemap.xml, but this crawl did not read any sitemap. Whether the sitemap is complete and lists only indexable URLs is unknown. Enable sitemap crawling in the crawl configuration.
- **JavaScript rendering:** off. The JavaScript tab and the checks for blocked resources, background images and image sizes have no data.
- **Structured data, PageSpeed, mobile, accessibility, near duplicates:** not configured for this crawl.
- **Images in WebP format:** four internal screenshots (for example /assets/screenshots/dashboard-de-dark.webp) were found but not fetched, because this file type is switched off in the configuration. Their size and status are unknown.
- **Analytics and Search Console:** not connected, so this report says nothing about traffic, rankings or whether pages are actually indexed.

## Next steps
1. Rewrite the titles of /faq/, /handbuch/ and /en/manual/ (finding 1).
2. Shorten the two homepage meta descriptions (finding 3).
3. Give the German download page its own title and H1 (finding 2), and replace the "Details" link text on both FAQ pages.
4. Crawl again with sitemap crawling and JavaScript rendering on, and include the WebP images, so the gaps above can be checked.
5. Add Content-Security-Policy and X-Frame-Options at the web server when convenient.

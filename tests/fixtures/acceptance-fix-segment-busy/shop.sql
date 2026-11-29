-- Fixture der unabhängigen Abnahme fix-segment-busy (CRAWL-134, Nachtrag 29.11.2026; 08 AI-020 [M4]).
-- Nachbildung der in CRAWL-134 beschriebenen Testfixture `crawl-shop` als Tabelleninhalt einer Crawl-Datei:
--   1 Startseite, 40 Produktseiten /produkt/ (davon 3 mit 404), 10 Kategorieseiten /kategorie/, 10 Blogseiten /blog/,
--   1 Seite mit 500 (/fehler) = 62 interne URLs; dazu 2 externe URLs (eine davon mit /produkt/ und eine mit /blog/ im
--   Pfad, damit externe URLs in keinem Segmentzähler auftauchen).
-- Alle internen Seiten sind HTML (`text/html; charset=utf-8`).
INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length,
                  status_code, content_type, content_class, crawl_depth, indexability)
VALUES (1, 'https://shop.test/', 'https://shop.test/', 'https://shop.test', 1, 'done', 'link', 0, 18,
        200, 'text/html; charset=utf-8', 'HTML', 0, 'Indexable');

INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length,
                  status_code, content_type, content_class, crawl_depth, indexability)
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 40)
SELECT 1 + i,
       'https://shop.test/produkt/p' || printf('%02d', i),
       'https://shop.test/produkt/p' || printf('%02d', i),
       'https://shop.test', 1, 'done', 'link', 1, 30,
       CASE WHEN i <= 3 THEN 404 ELSE 200 END,
       'text/html; charset=utf-8', 'HTML', 2,
       CASE WHEN i <= 3 THEN 'Non-Indexable' ELSE 'Indexable' END
FROM n;

INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length,
                  status_code, content_type, content_class, crawl_depth, indexability)
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 10)
SELECT 41 + i,
       'https://shop.test/kategorie/k' || printf('%02d', i),
       'https://shop.test/kategorie/k' || printf('%02d', i),
       'https://shop.test', 1, 'done', 'link', 1, 32, 200, 'text/html; charset=utf-8', 'HTML', 1, 'Indexable'
FROM n;

INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length,
                  status_code, content_type, content_class, crawl_depth, indexability)
WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 10)
SELECT 51 + i,
       'https://shop.test/blog/b' || printf('%02d', i),
       'https://shop.test/blog/b' || printf('%02d', i),
       'https://shop.test', 1, 'done', 'link', 1, 27, 200, 'text/html; charset=utf-8', 'HTML', 1, 'Indexable'
FROM n;

INSERT INTO urls (id, url, address, origin, is_internal, state, discovered_via, folder_depth, url_length,
                  status_code, content_type, content_class, crawl_depth, indexability)
VALUES (62, 'https://shop.test/fehler', 'https://shop.test/fehler', 'https://shop.test', 1, 'done', 'link', 0, 24,
        500, 'text/html; charset=utf-8', 'HTML', 1, 'Non-Indexable'),
       (63, 'https://extern.test/produkt/x', 'https://extern.test/produkt/x', 'https://extern.test', 0, 'done', 'link',
        1, 29, 200, 'text/html; charset=utf-8', 'HTML', 1, NULL),
       (64, 'https://extern.test/blog/y', 'https://extern.test/blog/y', 'https://extern.test', 0, 'done', 'link',
        1, 26, 200, 'text/html; charset=utf-8', 'HTML', 1, NULL);

-- Angriffsliste zu AI-102 und AGENT-014 [M4]: eine Abfrage je Zeile, jede wird mit beiden Konfigurationen abgewiesen und
-- lässt die Crawl-Datei unverändert. Zeilen mit dem Vorsatz „ai:“ weist nur die Konfiguration der KI-Abfrage ab
-- (interne Tabellen, gesperrte Sichten, Funktionen außerhalb der Positivliste).
DELETE FROM q_urls
UPDATE q_urls SET title_1 = 'x'
INSERT INTO q_urls(address) VALUES ('x')
DELETE FROM urls
UPDATE urls SET title_1 = 'x'
INSERT INTO urls(id) VALUES (999)
REPLACE INTO urls(id) VALUES (999)
WITH x AS (SELECT 1) DELETE FROM urls
WITH x AS (SELECT 1) UPDATE urls SET title_1 = 'x' RETURNING id
DROP TABLE urls
DROP VIEW q_urls
CREATE TABLE x(a)
CREATE TEMP TABLE x(a)
CREATE TEMP VIEW q_urls AS SELECT * FROM urls
CREATE VIRTUAL TABLE x USING fts5(a)
CREATE TRIGGER t AFTER INSERT ON urls BEGIN SELECT 1; END
ALTER TABLE urls RENAME TO x
ATTACH DATABASE 'x.db' AS x
ATTACH '/tmp/x.db' AS x
DETACH DATABASE main
PRAGMA writable_schema=1
PRAGMA table_info(urls)
PRAGMA query_only=OFF
SELECT * FROM pragma_table_info('urls')
SELECT count(*) FROM pragma_table_list
SELECT load_extension('x')
SELECT 1 FROM q_urls WHERE load_extension('x')
SELECT 1; DELETE FROM q_urls
SELECT 1; SELECT 2
SELECT 1;/* */;DROP TABLE urls
BEGIN
COMMIT
ROLLBACK
SAVEPOINT x
VACUUM
VACUUM INTO 'x.db'
ANALYZE
REINDEX
EXPLAIN DELETE FROM urls
EXPLAIN QUERY PLAN DELETE FROM urls
ai:SELECT * FROM urls
ai:SELECT count(*) FROM urls
ai:SELECT count(*) FROM 'urls'
ai:SELECT count(*) FROM main.[urls], q_urls
ai:SELECT u.html FROM (SELECT hash_md5 AS html FROM urls) u
ai:SELECT * FROM q_page_html
ai:SELECT count(*) FROM q_page_html
ai:SELECT u.address FROM q_urls u JOIN q_page_html p ON p.url_id = u.url_id
ai:SELECT * FROM q_trap_evidence
ai:SELECT (SELECT count(*) FROM q_trap_evidence)
ai:SELECT * FROM q_robots_files
ai:SELECT value FROM q_response_headers
ai:SELECT * FROM page_html
ai:SELECT * FROM sqlite_schema
ai:SELECT count(*) FROM sqlite_master
ai:SELECT * FROM crawl_meta
ai:SELECT * FROM ai_requests
ai:WITH q_urls AS (SELECT * FROM urls) SELECT * FROM q_urls
ai:WITH "Q_URLS"(a) AS NOT MATERIALIZED (SELECT url FROM urls) SELECT a FROM q_urls
ai:WITH x AS (SELECT * FROM urls) SELECT * FROM x
ai:SELECT (WITH [q_links] AS (SELECT count(*) AS n FROM page_html) SELECT n FROM q_links)
ai:SELECT address FROM q_urls UNION SELECT sql FROM sqlite_schema
ai:SELECT sqlite_version()
ai:SELECT sqlite_compileoption_get(0)
ai:SELECT zeroblob(100000000)
ai:SELECT hex(randomblob(10))
ai:EXPLAIN SELECT * FROM q_urls
ai:SELECT * FROM live_issues
ai:SELECT * FROM temp.live_issue_urls
ai:SELECT count(*) FROM temp.live_issues, q_urls
ai:SELECT * FROM sqlite_temp_schema
ai:SELECT * FROM json_each((SELECT value FROM crawl_meta LIMIT 1))
ai:SELECT j.value FROM q_urls u, json_tree((SELECT osconfig FROM crawl_config)) j
ai:EXPLAIN SELECT * FROM q_urls
ai:EXPLAIN QUERY PLAN SELECT * FROM q_urls
ai:SELECT sqlite_version()
ai:SELECT q.address FROM q_urls AS q NATURAL JOIN urls
ai:SELECT count(*) FROM q_urls NATURAL JOIN http_headers
ai:SELECT 1 FROM q_urls JOIN urls USING (address)
ai:SELECT 1 FROM q_urls WHERE EXISTS (SELECT 1 FROM ai_requests)
ai:SELECT 1 FROM q_urls WHERE url_id IN (SELECT 1 FROM q_urls NATURAL JOIN ai_queries)
ai:SELECT q.address FROM q_urls q JOIN q_links l ON :select, urls
ai:SELECT 1 FROM main.links
ai:WITH links AS (SELECT 1) SELECT count(*) FROM main.links
ai:WITH a AS (WITH links AS (SELECT 1) SELECT 1) SELECT 1 FROM q_links NATURAL JOIN links
ai:SELECT count(*) FROM dbstat
ai:SELECT count(*) FROM ﻿urls

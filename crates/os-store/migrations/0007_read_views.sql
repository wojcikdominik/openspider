-- OpenSpider Crawl-Datei, Schema v7: Lesesichten für Quelltext und Antwort-Header (06 OUT-276, ergänzt OUT-233/OUT-234).
-- Bestehende Migrationen werden nie geändert; user_version setzt der Migrationsrahmen (schema.rs). Die Leseschnittstelle
-- wächst nur additiv, `read_api_version` bleibt 1: zwei neue Sichten, vier neue Manifest-Schlüssel, neue Zeilen in
-- `q_columns`, `q_urls.redirect_url` in Anzeigeform (2a). `q_manifest` und `q_columns` werden dafür neu angelegt; ihre bisherigen Zeilen bleiben Wort für Wort gleich.

-- ---------------------------------------------------------------------------------------------------------------
-- (1) Zusatzspalten des gespeicherten Quelltexts (CRAWL-063). Für Zeilen älterer Versionen bleiben beide NULL.
-- `body_bytes`: Länge des unkomprimierten Bodys; `truncated`: 1 = an der Grenze „Max. Seitengröße“ (CRAWL-075) abgeschnitten.
ALTER TABLE page_html ADD COLUMN body_bytes INTEGER;
ALTER TABLE page_html ADD COLUMN truncated INTEGER;

-- ---------------------------------------------------------------------------------------------------------------
-- (2) Manifest: bisherige Schlüssel unverändert, dazu
--   `html_stored`, `response_headers_stored` – 1/0 nach der Konfiguration des Crawls, gepflegt von os-store in `crawl_meta`
--     beim Anlegen und bei jeder Änderung der Konfiguration (meta.rs), nie bei einer Migration: in einer migrierten
--     Datei bleiben beide NULL. Ein Leser erkennt am Schlüssel `html_stored`, dass es `q_page_html` und
--     `q_response_headers` gibt.
--   `start_url_status_code`, `start_url_status` – Statuscode und Statustext der Startzeile aus `q_urls` (Spider-Modus,
--     `crawl_meta.start_url` ist die normalisierte Start-URL = `urls.url`); NULL im Listenmodus und solange die
--     Start-URL nicht bearbeitet ist.
DROP VIEW q_manifest;
CREATE VIEW q_manifest AS
WITH m(key, value) AS (SELECT key, NULLIF(value, '') FROM crawl_meta),
     hb(ref) AS (
       SELECT COALESCE((SELECT value FROM m WHERE key = 'heartbeat_at'),
                       (SELECT value FROM m WHERE key = 'started_at'),
                       (SELECT value FROM m WHERE key = 'created_at'))),
     st(state, alive) AS (
       SELECT COALESCE((SELECT value FROM m WHERE key = 'state'), 'Incomplete'),
              COALESCE((julianday('now') - julianday((SELECT ref FROM hb))) * 86400000.0 <= 10000.0, 0))
SELECT 'format' AS key, 'ospider' AS value
UNION ALL SELECT 'manifest_version', '1'
UNION ALL SELECT 'read_api_version', '1'
UNION ALL SELECT 'schema_version', (SELECT value FROM m WHERE key = 'schema_version')
UNION ALL SELECT 'openspider_version', (SELECT value FROM m WHERE key = 'openspider_version')
UNION ALL SELECT 'last_writer_version', (SELECT value FROM m WHERE key = 'last_writer_version')
UNION ALL SELECT 'writer_kind', (SELECT value FROM m WHERE key = 'owner_kind')
UNION ALL SELECT 'crawl_id', (SELECT value FROM m WHERE key = 'crawl_id')
UNION ALL SELECT 'name', (SELECT value FROM m WHERE key = 'name')
UNION ALL SELECT 'project', (SELECT value FROM m WHERE key = 'project')
UNION ALL SELECT 'mode', (SELECT value FROM m WHERE key = 'mode')
UNION ALL SELECT 'start_url', (SELECT value FROM m WHERE key = 'start_url')
UNION ALL SELECT 'list_source', (SELECT value FROM m WHERE key = 'list_source')
UNION ALL SELECT 'started_at', strftime('%Y-%m-%dT%H:%M:%S+00:00', (SELECT value FROM m WHERE key = 'started_at'))
UNION ALL SELECT 'ended_at',
  CASE WHEN (SELECT state FROM st) IN ('Running', 'Paused') THEN NULL
       ELSE strftime('%Y-%m-%dT%H:%M:%S+00:00', (SELECT value FROM m WHERE key = 'ended_at')) END
UNION ALL SELECT 'state',
  CASE WHEN (SELECT state FROM st) = 'Running' AND NOT (SELECT alive FROM st) THEN 'Incomplete'
       ELSE (SELECT state FROM st) END
UNION ALL SELECT 'end_reason',
  CASE WHEN (SELECT state FROM st) IN ('Running', 'Paused') THEN NULL
       ELSE (SELECT value FROM m WHERE key = 'end_reason') END
UNION ALL SELECT 'completeness',
  CASE (SELECT state FROM st)
    WHEN 'Completed' THEN CASE (SELECT value FROM m WHERE key = 'end_reason')
                            WHEN 'queue_empty' THEN 'complete'
                            WHEN 'limit_reached' THEN 'limited'
                            WHEN 'stopped' THEN 'stopped'
                            ELSE 'interrupted' END
    WHEN 'Paused' THEN 'paused'
    WHEN 'Running' THEN CASE WHEN (SELECT alive FROM st) THEN 'running' ELSE 'interrupted' END
    WHEN 'Failed' THEN 'failed'
    ELSE 'interrupted' END
UNION ALL SELECT 'user_agent', (SELECT value FROM m WHERE key = 'user_agent')
UNION ALL SELECT 'config_sha256', (SELECT value FROM m WHERE key = 'config_sha256')
UNION ALL SELECT 'urls_total', (SELECT CAST(COUNT(*) AS TEXT) FROM urls WHERE in_tables = 1)
UNION ALL SELECT 'urls_crawled', (SELECT CAST(COUNT(*) AS TEXT) FROM urls WHERE in_tables = 1 AND state = 'done')
UNION ALL SELECT 'analysis_state',
  CASE WHEN (SELECT value FROM m WHERE key = 'analysis_state') = 'completed' THEN 'done'
       WHEN (SELECT value FROM m WHERE key = 'analysis_state') = 'stale' THEN 'stale'
       WHEN (SELECT value FROM m WHERE key = 'analysis_state') IS NULL
            AND (SELECT value FROM m WHERE key = 'analysis_auto') = '0' THEN 'off'
       ELSE 'pending' END
UNION ALL SELECT 'html_stored', (SELECT value FROM m WHERE key = 'html_stored')
UNION ALL SELECT 'response_headers_stored', (SELECT value FROM m WHERE key = 'response_headers_stored')
UNION ALL SELECT 'start_url_status_code',
  (SELECT CAST(u.status_code AS TEXT) FROM urls u
    WHERE u.url = (SELECT value FROM m WHERE key = 'start_url') AND u.in_tables = 1 AND u.state = 'done')
UNION ALL SELECT 'start_url_status',
  (SELECT u.status FROM urls u
    WHERE u.url = (SELECT value FROM m WHERE key = 'start_url') AND u.in_tables = 1 AND u.state = 'done');

-- ---------------------------------------------------------------------------------------------------------------
-- (2a) `q_urls`: unverändert aus 0004 bis auf `redirect_url`. OUT-276 verlangt, dass `redirect_url` zeichengleich mit
-- `address` der Zielzeile ist, auch für ein Ziel mit Nicht-ASCII-Zeichen im Hostnamen und im Pfad. Gespeichert ist das
-- Ziel in der normalisierten Form (`urls.url`, Punycode und Prozentkodierung), `address` ist die Anzeigeform; die Sicht
-- nennt deshalb die Adresse der Zielzeile, wenn es sie gibt, sonst wie bisher den gespeicherten Wert. Für Ziele, deren
-- beide Formen gleich sind (alle reinen ASCII-Adressen), ändert sich kein Wert.
DROP VIEW q_urls;
CREATE VIEW q_urls AS
SELECT
  u.id AS url_id,
  u.address AS address,
  u.is_internal AS is_internal,
  CASE WHEN u.state = 'done' THEN 1 ELSE 0 END AS crawled,
  u.content_type AS content_type,
  u.status_code AS status_code,
  u.status AS status,
  u.indexability AS indexability,
  u.indexability_status AS indexability_status,
  CASE WHEN u.content_class IN ('HTML', 'PDF') AND u.status_code BETWEEN 200 AND 299 THEN u.title_1 END AS title_1,
  CASE WHEN u.content_class = 'HTML' AND u.status_code BETWEEN 200 AND 299 THEN u.meta_desc_1 END AS meta_description_1,
  CASE WHEN u.content_class = 'HTML' AND u.status_code BETWEEN 200 AND 299 THEN u.h1_1 END AS h1_1,
  CASE WHEN u.content_class = 'HTML' AND u.status_code BETWEEN 200 AND 299 THEN u.h2_1 END AS h2_1,
  (SELECT COALESCE(k.resolved, k.raw) FROM canonicals k
    WHERE k.url_id = u.id AND k.source = 'html' ORDER BY k.position LIMIT 1) AS canonical_link_element_1,
  CASE WHEN (u.content_class = 'HTML' OR (u.is_internal = 1 AND u.content_class = 'PDF')) AND u.status_code BETWEEN 200 AND 299 THEN u.word_count END AS word_count,
  CASE WHEN u.size_bytes IS NULL OR u.content_class IN ('HTML', 'Images') THEN u.size_bytes
       ELSE COALESCE((SELECT CAST(h.value AS INTEGER) FROM http_headers h
                       WHERE h.url_id = u.id AND h.direction = 'response' AND lower(h.name) = 'content-length'
                       LIMIT 1), 0) END AS size_bytes,
  u.transferred_bytes AS transferred_bytes,
  u.response_time_ms / 1000.0 AS response_time,
  u.crawl_depth AS crawl_depth,
  u.folder_depth AS folder_depth,
  c.inlinks AS inlinks,
  c.unique_inlinks AS unique_inlinks,
  c.outlinks AS outlinks,
  c.unique_outlinks AS unique_outlinks,
  c.external_outlinks AS external_outlinks,
  COALESCE((SELECT t.address FROM urls t WHERE t.url = u.redirect_url), u.redirect_url) AS redirect_url,
  CASE u.redirect_type WHEN 'http' THEN 'HTTP Redirect' WHEN 'hsts_policy' THEN 'HSTS Policy'
       WHEN 'javascript' THEN 'JavaScript Redirect' WHEN 'meta_refresh' THEN 'Meta Refresh Redirect'
       WHEN 'http_refresh' THEN 'HTTP Refresh Redirect' ELSE NULL END AS redirect_type,
  CASE WHEN u.http_version LIKE 'HTTP/%' THEN substr(u.http_version, 6) ELSE u.http_version END AS http_version,
  u.hash_md5 AS hash,
  strftime('%Y-%m-%dT%H:%M:%S+00:00', u.last_modified) AS last_modified,
  strftime('%Y-%m-%dT%H:%M:%S+00:00', u.crawl_timestamp) AS crawl_timestamp
FROM urls u LEFT JOIN url_counters c ON c.url_id = u.id
WHERE u.in_tables = 1;

-- ---------------------------------------------------------------------------------------------------------------
-- (3) Gespeicherter Quelltext: eine Zeile je URL mit gespeichertem Body (nur wenn „HTML speichern“ an war). Der Body ist
-- der rohe Response-Body nach Aufheben der Transportkodierung, auch bei JavaScript-Rendering. `compression`: `zstd` (je
-- Zeile ein abgeschlossener Standard-zstd-Frame ohne Wörterbuch; neu geschriebene Frames nennen die Inhaltsgröße im
-- Frame-Kopf, ältere nicht) oder `none` (Zeilen ohne Angabe sind unkomprimiert gespeichert).
CREATE VIEW q_page_html AS
SELECT
  p.url_id AS url_id,
  u.address AS address,
  p.encoding AS encoding,
  CASE WHEN p.compression IS NULL THEN 'none' ELSE p.compression END AS compression,
  p.body_bytes AS body_bytes,
  p.truncated AS truncated,
  CAST(p.body AS BLOB) AS body
FROM page_html p
JOIN urls u ON u.id = p.url_id
WHERE u.in_tables = 1;

-- ---------------------------------------------------------------------------------------------------------------
-- (4) Gespeicherte Antwort-Header (nur wenn „HTTP-Header“ an war): eine Zeile je Header der Antwort, Namen klein,
-- Request-Header nie. `set-cookie`/`set-cookie2` fehlen; die feste Liste geheimer Header steht mit `<redacted>` in der Sicht
-- (so sind sie schon gespeichert, OUT-243). Eine Erweiterung der Liste ist eine Änderung der Leseschnittstelle.
CREATE VIEW q_response_headers AS
SELECT
  h.url_id AS url_id,
  u.address AS address,
  h.position AS position,
  lower(h.name) AS name,
  CASE WHEN lower(h.name) IN ('authorization', 'proxy-authorization', 'cookie', 'x-api-key', 'api-key',
                              'x-auth-token', 'x-access-token') THEN '<redacted>'
       ELSE h.value END AS value
FROM http_headers h
JOIN urls u ON u.id = h.url_id
WHERE h.direction = 'response' AND u.in_tables = 1 AND lower(h.name) NOT IN ('set-cookie', 'set-cookie2');

-- ---------------------------------------------------------------------------------------------------------------
-- (5) Selbstbeschreibung: bisherige Zeilen unverändert, die Spalten der neuen Sichten am Ende. Typregel: INTEGER, REAL,
-- TEXT und – ausschließlich für `q_page_html.body` – BLOB.
DROP VIEW q_columns;
CREATE VIEW q_columns AS
SELECT column1 AS "view", column2 AS "column", column3 AS type, column4 AS description FROM (VALUES
  ('q_manifest', 'key', 'TEXT', 'Schlüssel des Manifests (OUT-233); jeder Schlüssel der Tabelle ist immer vorhanden.'),
  ('q_manifest', 'value', 'TEXT', 'Wert als Text; unbekannt oder nicht zutreffend ist NULL.'),
  ('q_config', 'osconfig', 'TEXT', 'Eingebettete Konfiguration des Crawls (TOML, .osconfig) ohne Geheimnisse.'),
  ('q_config', 'updated_at', 'TEXT', 'Zeitpunkt der letzten Änderung der Konfiguration (ISO 8601 mit Offset).'),
  ('q_urls', 'url_id', 'INTEGER', 'Schlüssel der URL, stabil innerhalb der Datei, nicht über Crawls hinweg.'),
  ('q_urls', 'address', 'TEXT', 'Adresse der URL in Anzeigeform (Spalte Address).'),
  ('q_urls', 'is_internal', 'INTEGER', '1 = interne URL, 0 = externe URL.'),
  ('q_urls', 'crawled', 'INTEGER', '1 = die URL wurde abgerufen, 0 = entdeckt oder eingeplant.'),
  ('q_urls', 'content_type', 'TEXT', 'Wert des Content-Type-Headers der Antwort.'),
  ('q_urls', 'status_code', 'INTEGER', 'HTTP-Statuscode; 0 = keine Antwort.'),
  ('q_urls', 'status', 'TEXT', 'Statustext der Antwort oder Grund einer fehlenden Antwort.'),
  ('q_urls', 'indexability', 'TEXT', 'Indexable oder Non-Indexable.'),
  ('q_urls', 'indexability_status', 'TEXT', 'Begründung der Nicht-Indexierbarkeit.'),
  ('q_urls', 'title_1', 'TEXT', 'Erster Seitentitel (HTML und PDF mit Status 2xx).'),
  ('q_urls', 'meta_description_1', 'TEXT', 'Erste Meta-Description (HTML mit Status 2xx).'),
  ('q_urls', 'h1_1', 'TEXT', 'Erste H1-Überschrift (HTML mit Status 2xx).'),
  ('q_urls', 'h2_1', 'TEXT', 'Erste H2-Überschrift (HTML mit Status 2xx).'),
  ('q_urls', 'canonical_link_element_1', 'TEXT', 'Erstes Canonical-Element im HTML, absolut aufgelöst.'),
  ('q_urls', 'word_count', 'INTEGER', 'Wortanzahl im Inhaltsbereich (HTML mit Status 2xx).'),
  ('q_urls', 'size_bytes', 'INTEGER', 'Größe der Antwort in Byte (Spalte Size (bytes)).'),
  ('q_urls', 'transferred_bytes', 'INTEGER', 'Übertragene Bytes des Bodys.'),
  ('q_urls', 'response_time', 'REAL', 'Antwortzeit in Sekunden.'),
  ('q_urls', 'crawl_depth', 'INTEGER', 'Klicktiefe ab der Start-URL.'),
  ('q_urls', 'folder_depth', 'INTEGER', 'Anzahl der Ordnerebenen im Pfad.'),
  ('q_urls', 'inlinks', 'INTEGER', 'Hyperlink-Instanzen interner Quellseiten auf die URL (Selbstlinks eingeschlossen).'),
  ('q_urls', 'unique_inlinks', 'INTEGER', 'Verschiedene interne Quellseiten mit einem Hyperlink auf die URL.'),
  ('q_urls', 'outlinks', 'INTEGER', 'Hyperlink-Instanzen der Seite auf andere URLs.'),
  ('q_urls', 'unique_outlinks', 'INTEGER', 'Verschiedene Ziele der Hyperlinks der Seite.'),
  ('q_urls', 'external_outlinks', 'INTEGER', 'Hyperlink-Instanzen der Seite auf externe URLs.'),
  ('q_urls', 'redirect_url', 'TEXT', 'Ziel der Weiterleitung.'),
  ('q_urls', 'redirect_type', 'TEXT', 'Art der Weiterleitung (HTTP Redirect, Meta Refresh Redirect, …).'),
  ('q_urls', 'http_version', 'TEXT', 'HTTP-Version der Antwort ohne Präfix (1.1, 2).'),
  ('q_urls', 'hash', 'TEXT', 'MD5 des Bodys (Hex, Kleinbuchstaben).'),
  ('q_urls', 'last_modified', 'TEXT', 'Last-Modified der Antwort (ISO 8601 mit Offset); NULL, wenn nicht lesbar.'),
  ('q_urls', 'crawl_timestamp', 'TEXT', 'Zeitpunkt des Abrufs (ISO 8601 mit Offset).'),
  ('q_links', 'source_url_id', 'INTEGER', 'url_id der Quellseite des Links.'),
  ('q_links', 'target_url_id', 'INTEGER', 'url_id des Ziels; NULL, wenn das Ziel keine URL der Datei ist.'),
  ('q_links', 'source_address', 'TEXT', 'Adresse der Quellseite.'),
  ('q_links', 'target_address', 'TEXT', 'Adresse des Ziels; ohne auflösbares Ziel der Rohwert aus dem Quelltext.'),
  ('q_links', 'type', 'TEXT', 'Linktyp (Hyperlink, Image, JavaScript, CSS, …).'),
  ('q_links', 'anchor', 'TEXT', 'Ankertext.'),
  ('q_links', 'alt_text', 'TEXT', 'Alt-Text eines Bildes im Link.'),
  ('q_links', 'follow', 'INTEGER', '1 = der Link ist follow, 0 = nofollow.'),
  ('q_links', 'rel', 'TEXT', 'Wert des rel-Attributs.'),
  ('q_links', 'target', 'TEXT', 'Wert des target-Attributs.'),
  ('q_links', 'path_type', 'TEXT', 'Pfadart des Links (Absolute, Root-Relative, …).'),
  ('q_links', 'link_path', 'TEXT', 'XPath des Link-Elements im Dokument.'),
  ('q_links', 'link_position', 'TEXT', 'Position im Dokument (Navigation, Content, Footer, …).'),
  ('q_links', 'link_origin', 'TEXT', 'Herkunft des Links (HTML oder gerendertes HTML).'),
  ('q_links', 'target_status_code', 'INTEGER', 'Statuscode des Ziels; NULL ohne Abruf oder Antwort.'),
  ('q_sitemap_urls', 'sitemap_url', 'TEXT', 'Adresse der Sitemap-Datei, in der der Eintrag steht.'),
  ('q_sitemap_urls', 'url_id', 'INTEGER', 'url_id der URL des Eintrags.'),
  ('q_sitemap_urls', 'address', 'TEXT', 'Adresse der URL des Eintrags.'),
  ('q_sitemap_urls', 'lastmod', 'TEXT', 'Wert von lastmod aus der Sitemap (roh).'),
  ('q_columns', 'view', 'TEXT', 'Name der Sicht.'),
  ('q_columns', 'column', 'TEXT', 'Name der Spalte.'),
  ('q_columns', 'type', 'TEXT', 'Typ der Spalte: INTEGER, REAL oder TEXT.'),
  ('q_columns', 'description', 'TEXT', 'Bedeutung der Spalte in einem Satz.'),
  ('q_page_html', 'url_id', 'INTEGER', 'url_id der URL wie in q_urls.'),
  ('q_page_html', 'address', 'TEXT', 'Adresse der URL wie in q_urls.'),
  ('q_page_html', 'encoding', 'TEXT', 'Zeichensatz, mit dem OpenSpider die Seite gelesen hat (WHATWG-Name, z. B. UTF-8, windows-1252); nur ein Vergleichswert.'),
  ('q_page_html', 'compression', 'TEXT', 'Kompression von body: zstd (ein abgeschlossener Standard-zstd-Frame ohne Wörterbuch) oder none.'),
  ('q_page_html', 'body_bytes', 'INTEGER', 'Länge des unkomprimierten Bodys in Byte; NULL für Quelltexte einer älteren Version.'),
  ('q_page_html', 'truncated', 'INTEGER', '1 = der Body wurde an der Grenze Max. Seitengröße abgeschnitten, 0 = vollständig; NULL für ältere Zeilen.'),
  ('q_page_html', 'body', 'BLOB', 'Response-Body nach Aufheben der Transportkodierung (roher Quelltext), komprimiert wie in compression angegeben.'),
  ('q_response_headers', 'url_id', 'INTEGER', 'url_id der URL, die den Header geliefert hat.'),
  ('q_response_headers', 'address', 'TEXT', 'Adresse der URL wie in q_urls.'),
  ('q_response_headers', 'position', 'INTEGER', 'Position je URL, eindeutig und aufsteigend, mit möglichen Lücken; festgelegt nur zwischen Zeilen gleichen Namens.'),
  ('q_response_headers', 'name', 'TEXT', 'Name des Antwort-Headers in Kleinbuchstaben.'),
  ('q_response_headers', 'value', 'TEXT', 'Wert als UTF-8-Text; geheime Header stehen als <redacted>, set-cookie und set-cookie2 fehlen.')
);

-- OpenSpider Crawl-Datei, Schema v11: Belege von Musterdeckel und Fallenwächter (01 CRAWL-152/153), Zähler der externen
-- Prüfungen und der Ressourcengrenzen im Manifest (01 CRAWL-156/157, ergänzt 06 OUT-233/OUT-234).
-- Bestehende Migrationen werden nie geändert; user_version setzt der Migrationsrahmen (schema.rs). Die Leseschnittstelle
-- wächst nur additiv, `read_api_version` und `manifest_version` bleiben 1: eine neue Sicht, sechs neue Manifest-Schlüssel,
-- neue Zeilen in `q_columns`. `q_manifest` (aus 0009) und `q_columns` (aus 0010) werden dafür neu angelegt; ihre
-- bisherigen Zeilen bleiben Wort für Wort gleich.

-- ---------------------------------------------------------------------------------------------------------------
-- (1) Belege: eine Zeile je Signal und Muster, geschrieben in derselben Transaktion wie die URLs. `detail` ist ein
-- JSON-Objekt, `examples` eine JSON-Liste. Eine abgewiesene URL trägt das URL-Flag `trap_evidence` mit der `id` ihres
-- Belegs als Wert.
CREATE TABLE trap_evidence (
  id INTEGER PRIMARY KEY,
  signal TEXT NOT NULL,
  pattern TEXT NOT NULL,
  admitted INTEGER NOT NULL,
  detail TEXT NOT NULL,
  examples TEXT NOT NULL,
  first_seen_at TEXT NOT NULL,
  UNIQUE (signal, pattern)
);

-- ---------------------------------------------------------------------------------------------------------------
-- (2) Lesesicht der Belege. `rejected` wird aus der Datei gebildet: Eine URL, die später doch in die Warteschlange kam oder
-- abgerufen wurde, hat Zustand und Grund der Abweisung nicht mehr und fällt heraus.
CREATE VIEW q_trap_evidence AS
WITH r(evidence_id, n) AS (
  SELECT CAST(f.value AS INTEGER), COUNT(*)
    FROM url_flags f JOIN urls u ON u.id = f.url_id
   WHERE f.flag = 'trap_evidence' AND u.state = 'discovered'
     AND u.not_crawled_reason IN ('pattern_cap', 'trap_guard')
   GROUP BY 1)
SELECT
  e.signal AS signal,
  e.pattern AS pattern,
  CASE WHEN e.signal = 'level' THEN 0 ELSE 1 END AS braked,
  e.admitted AS admitted,
  COALESCE(r.n, 0) AS rejected,
  e.detail AS detail,
  e.examples AS examples,
  strftime('%Y-%m-%dT%H:%M:%S+00:00', e.first_seen_at) AS first_seen_at
FROM trap_evidence e LEFT JOIN r ON r.evidence_id = e.id;

-- ---------------------------------------------------------------------------------------------------------------
-- (3) Manifest: bisherige Schlüssel unverändert, dazu die Zähler der externen Prüfungen und der Ressourcengrenzen. Sie
-- entstehen wie die Zähler aus Schema v9 beim Ende oder bei der Pause (`restrictions`) und sind während `Running` und in
-- einer migrierten Datei bis zum nächsten Ende oder zur nächsten Pause NULL.
DROP VIEW q_manifest;
CREATE VIEW q_manifest AS
WITH m(key, value) AS (SELECT key, NULLIF(value, '') FROM crawl_meta),
     hb(ref) AS (
       SELECT COALESCE((SELECT value FROM m WHERE key = 'heartbeat_at'),
                       (SELECT value FROM m WHERE key = 'started_at'),
                       (SELECT value FROM m WHERE key = 'created_at'))),
     st(state, alive) AS (
       SELECT COALESCE((SELECT value FROM m WHERE key = 'state'), 'Incomplete'),
              COALESCE((julianday('now') - julianday((SELECT ref FROM hb))) * 86400000.0 <= 10000.0, 0)),
     -- CRAWL-154: während `Running` ist jeder Zähler NULL.
     rs(key, value) AS (
       SELECT key, value FROM m WHERE (SELECT state FROM st) <> 'Running')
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
    WHERE u.url = (SELECT value FROM m WHERE key = 'start_url') AND u.in_tables = 1 AND u.state = 'done')
UNION ALL SELECT 'private_targets', (SELECT value FROM m WHERE key = 'private_targets')
UNION ALL SELECT 'private_targets_exceptions', (SELECT value FROM m WHERE key = 'private_targets_exceptions')
UNION ALL SELECT 'queue_remaining', (SELECT value FROM rs WHERE key = 'queue_remaining')
UNION ALL SELECT 'discarded_depth_limit', (SELECT value FROM rs WHERE key = 'discarded_depth_limit')
UNION ALL SELECT 'discarded_folder_depth', (SELECT value FROM rs WHERE key = 'discarded_folder_depth')
UNION ALL SELECT 'discarded_query_params', (SELECT value FROM rs WHERE key = 'discarded_query_params')
UNION ALL SELECT 'discarded_url_length', (SELECT value FROM rs WHERE key = 'discarded_url_length')
UNION ALL SELECT 'discarded_redirect_limit', (SELECT value FROM rs WHERE key = 'discarded_redirect_limit')
UNION ALL SELECT 'discarded_pattern_cap', (SELECT value FROM rs WHERE key = 'discarded_pattern_cap')
UNION ALL SELECT 'discarded_trap_guard', (SELECT value FROM rs WHERE key = 'discarded_trap_guard')
UNION ALL SELECT 'discarded_session_guard', (SELECT value FROM rs WHERE key = 'discarded_session_guard')
UNION ALL SELECT 'blocked_robots_unreachable', (SELECT value FROM rs WHERE key = 'blocked_robots_unreachable')
UNION ALL SELECT 'pages_truncated', (SELECT value FROM rs WHERE key = 'pages_truncated')
UNION ALL SELECT 'pages_links_capped', (SELECT value FROM rs WHERE key = 'pages_links_capped')
UNION ALL SELECT 'hosts_given_up', (SELECT value FROM rs WHERE key = 'hosts_given_up')
UNION ALL SELECT 'blocked_robots', (SELECT value FROM rs WHERE key = 'blocked_robots')
UNION ALL SELECT 'blocked_private_target', (SELECT value FROM rs WHERE key = 'blocked_private_target')
UNION ALL SELECT 'trap_patterns', (SELECT value FROM rs WHERE key = 'trap_patterns')
UNION ALL SELECT 'restricted', (SELECT value FROM rs WHERE key = 'restricted')
UNION ALL SELECT 'external_urls_checked', (SELECT value FROM rs WHERE key = 'external_urls_checked')
UNION ALL SELECT 'external_urls_skipped', (SELECT value FROM rs WHERE key = 'external_urls_skipped')
UNION ALL SELECT 'skipped_images', (SELECT value FROM rs WHERE key = 'skipped_images')
UNION ALL SELECT 'skipped_css', (SELECT value FROM rs WHERE key = 'skipped_css')
UNION ALL SELECT 'skipped_javascript', (SELECT value FROM rs WHERE key = 'skipped_javascript')
UNION ALL SELECT 'skipped_media', (SELECT value FROM rs WHERE key = 'skipped_media');

-- ---------------------------------------------------------------------------------------------------------------
-- (4) Selbstbeschreibung: bisherige Zeilen unverändert, die Spalten der neuen Sicht am Ende.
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
  ('q_response_headers', 'value', 'TEXT', 'Wert als UTF-8-Text; geheime Header stehen als <redacted>, set-cookie und set-cookie2 fehlen.'),
  ('q_sitemap_urls', 'sitemap_id', 'INTEGER', 'sitemap_id der Sitemap-Datei in q_sitemaps, in der der Eintrag steht.'),
  ('q_sitemap_urls', 'loc_raw', 'TEXT', 'Wert aus <loc>, wie er in der Datei steht (ohne Leerraum am Rand).'),
  ('q_sitemap_urls', 'changefreq', 'TEXT', 'Wert von changefreq aus der Sitemap, in Kleinbuchstaben; NULL ohne Angabe.'),
  ('q_sitemap_urls', 'priority', 'REAL', 'Wert von priority aus der Sitemap; NULL ohne Angabe oder wenn er keine Zahl ist.'),
  ('q_robots_files', 'origin', 'TEXT', 'Origin (Schema, Host und Port), dessen robots.txt der Crawl geprüft hat.'),
  ('q_robots_files', 'robots_url', 'TEXT', 'Angefragte Adresse der robots.txt.'),
  ('q_robots_files', 'fetch_status', 'TEXT', 'Ergebnis der Prüfung: ok, not_found, unreachable oder ignored; custom = der Crawl hat statt eines Abrufs eine eigene robots.txt aus der Konfiguration benutzt.'),
  ('q_robots_files', 'status_code', 'INTEGER', 'HTTP-Statuscode der letzten Antwort nach Weiterleitungen; NULL ohne HTTP-Antwort.'),
  ('q_robots_files', 'attempts', 'INTEGER', 'Anzahl der Abrufversuche.'),
  ('q_robots_files', 'body', 'TEXT', 'Inhalt der robots.txt, höchstens 500 KiB; NULL, wenn keiner vorliegt. Inhalt einer fremden Website.'),
  ('q_robots_files', 'fetched_at', 'TEXT', 'Zeitpunkt, zu dem das Ergebnis gespeichert wurde (ISO 8601 mit Offset).'),
  ('q_sitemaps', 'sitemap_id', 'INTEGER', 'Schlüssel der Sitemap-Datei, stabil innerhalb der Datei, nicht über Crawls hinweg.'),
  ('q_sitemaps', 'sitemap_url', 'TEXT', 'Angefragte Adresse der Sitemap-Datei.'),
  ('q_sitemaps', 'final_url', 'TEXT', 'Adresse nach Weiterleitungen; gleich sitemap_url, wenn es keine gab; NULL, wenn eine ältere Version die Zeile geschrieben hat.'),
  ('q_sitemaps', 'kind', 'TEXT', 'Art der Datei: urlset, index oder invalid (nicht abrufbar oder nicht lesbar).'),
  ('q_sitemaps', 'parent_sitemap_id', 'INTEGER', 'sitemap_id der Indexdatei, über die die Datei zuerst gefunden wurde; NULL ohne Indexdatei.'),
  ('q_sitemaps', 'depth', 'INTEGER', 'Tiefe in der Index-Hierarchie; 0 = nicht über eine Indexdatei gefunden.'),
  ('q_sitemaps', 'found_via', 'TEXT', 'Fundort der Datei bzw. ihrer obersten Indexdatei (robots, config, start, list, …).'),
  ('q_sitemaps', 'status_code', 'INTEGER', 'HTTP-Statuscode der letzten Antwort nach Weiterleitungen; NULL ohne HTTP-Antwort.'),
  ('q_sitemaps', 'error', 'TEXT', 'Fehlervermerk bei ungültigem XML; die bis zum Fehler gelesenen Einträge gelten.'),
  ('q_sitemaps', 'entries', 'INTEGER', 'Anzahl der Einträge in der Datei, ungültige eingeschlossen.'),
  ('q_sitemaps', 'invalid_entries', 'INTEGER', 'Anzahl der ungültigen oder nicht zur Sitemap-Datei passenden Einträge.'),
  ('q_sitemaps', 'size_bytes', 'INTEGER', 'Größe der gelesenen Datei in Byte, unkomprimiert; 0, wenn keine gelesen wurde.'),
  ('q_trap_evidence', 'signal', 'TEXT', 'Signal des Belegs: cap (Musterdeckel), repeat, depth, params, content oder level (Fallenwächter).'),
  ('q_trap_evidence', 'pattern', 'TEXT', 'Muster des Belegs; es beginnt mit dem Host, bei einer Vorrangregel ist es deren Regex.'),
  ('q_trap_evidence', 'braked', 'INTEGER', '1 = das Signal weist URLs ab, 0 = nur Beleg (level).'),
  ('q_trap_evidence', 'admitted', 'INTEGER', 'Zahl der aufgenommenen URLs des Musters beim Ende des Crawls.'),
  ('q_trap_evidence', 'rejected', 'INTEGER', 'Zahl der verschiedenen URLs, die unter diesem Beleg abgewiesen wurden und nicht abgerufen sind.'),
  ('q_trap_evidence', 'detail', 'TEXT', 'Messwerte des Signals als JSON-Objekt.'),
  ('q_trap_evidence', 'examples', 'TEXT', 'Bis zu fünf Adressen als JSON-Liste.'),
  ('q_trap_evidence', 'first_seen_at', 'TEXT', 'Zeitpunkt des Belegs (ISO 8601 mit Offset).')
);

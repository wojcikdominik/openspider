-- OpenSpider Crawl-Datei, Schema v10: Lesesichten für robots.txt und Sitemap-Dateien (06 OUT-277, ergänzt OUT-234).
-- Bestehende Migrationen werden nie geändert; user_version setzt der Migrationsrahmen (schema.rs). Die Leseschnittstelle
-- wächst nur additiv, `read_api_version` und `manifest_version` bleiben 1: zwei neue Sichten, vier neue Spalten am Ende von
-- `q_sitemap_urls`, neue Zeilen in `q_columns`. Es gibt keinen neuen Manifest-Schlüssel; ein Leser erkennt die Sichten an
-- ihren Zeilen in `q_columns`.

-- ---------------------------------------------------------------------------------------------------------------
-- (1) Adresse der Sitemap-Datei nach Weiterleitungen. Die Migration setzt keinen Wert: Zeilen, die eine ältere Version
-- geschrieben hat, behalten NULL.
ALTER TABLE sitemaps ADD COLUMN final_url TEXT;

-- ---------------------------------------------------------------------------------------------------------------
-- (2) Eine Zeile je Origin, dessen robots.txt der Crawl geprüft hat. `body` ist Inhalt einer fremden Website und für die
-- KI-Abfrage gesperrt (read_api.rs, RAW_CONTENT_VIEWS). Bei `custom` (eigene robots.txt aus der Konfiguration, CRAWL-102)
-- gab es keinen Abruf, die Tabelle führt dafür den Status 200; die Sicht nennt ohne HTTP-Antwort NULL.
CREATE VIEW q_robots_files AS
SELECT
  r.origin AS origin,
  r.robots_url AS robots_url,
  r.fetch_status AS fetch_status,
  CASE WHEN r.fetch_status <> 'custom' THEN r.status_code END AS status_code,
  r.attempts AS attempts,
  r.body AS body,
  strftime('%Y-%m-%dT%H:%M:%S+00:00', r.fetched_at) AS fetched_at
FROM robots_files r;

-- ---------------------------------------------------------------------------------------------------------------
-- (3) Eine Zeile je verarbeiteter Sitemap-Datei. Der Rohinhalt wird nicht gespeichert.
CREATE VIEW q_sitemaps AS
SELECT
  s.id AS sitemap_id,
  s.url AS sitemap_url,
  s.final_url AS final_url,
  s.kind AS kind,
  s.parent_id AS parent_sitemap_id,
  s.depth AS depth,
  s.found_via AS found_via,
  s.status_code AS status_code,
  s.error AS error,
  s.entries AS entries,
  s.invalid_entries AS invalid_entries,
  s.size_bytes AS size_bytes
FROM sitemaps s;

-- ---------------------------------------------------------------------------------------------------------------
-- (4) Einträge der Sitemaps: die bisherigen vier Spalten unverändert (wie in 0003), die neuen am Ende.
DROP VIEW q_sitemap_urls;
CREATE VIEW q_sitemap_urls AS
SELECT
  sm.url AS sitemap_url,
  e.url_id AS url_id,
  u.address AS address,
  e.lastmod AS lastmod,
  e.sitemap_id AS sitemap_id,
  e.loc_raw AS loc_raw,
  e.changefreq AS changefreq,
  e.priority AS priority
FROM sitemap_entries e
JOIN sitemaps sm ON sm.id = e.sitemap_id
JOIN urls u ON u.id = e.url_id;

-- ---------------------------------------------------------------------------------------------------------------
-- (5) Selbstbeschreibung: bisherige Zeilen unverändert (wie in 0007), die neuen am Ende.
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
  ('q_sitemaps', 'size_bytes', 'INTEGER', 'Größe der gelesenen Datei in Byte, unkomprimiert; 0, wenn keine gelesen wurde.')
);

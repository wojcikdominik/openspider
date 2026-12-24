-- OpenSpider Crawl-Datei, Schema v12: Bündelpaket für Release 1.2 (docs/plan/M4.md 4.7.1, M4-R0a). Tabellen und Spalten für
-- DataForSEO (09 Anhang A), Social-Tab (03 TECH-320 … 323), Bild-title (02 ONPAGE-182) und KI (08 AI-013, AI-020, AI-073;
-- 04 INTEG-181, INTEG-183). Bis das jeweilige Paket sie füllt, bleiben die Tabellen leer und die Spalten NULL bzw. 0.
-- Bestehende Migrationen werden nie geändert; user_version setzt der Migrationsrahmen (schema.rs). Von den
-- `q_`-Sichten ändert sich nur `q_urls` (Größe, Teil 5), ohne neue Spalte; `read_api_version` bleibt 1. Kommentare stehen vor `CREATE TABLE`, damit sie nicht in sqlite_master landen
-- (Schema-Ausgabe des MCP, E23).

-- (1) DataForSEO (09 Anhang A). environment: 'live' | 'sandbox' (D4S-003); Beträge in Mikro-USD (D4S-014).
-- dfs_cache: D4S-015, D4S-016; auch Relevant Pages (D4S-025), Backlink-Details (D4S-034)
CREATE TABLE dfs_cache (
  environment TEXT NOT NULL CHECK(environment IN ('live','sandbox')),
  endpoint TEXT NOT NULL, target TEXT NOT NULL, market TEXT NOT NULL DEFAULT '', device TEXT NOT NULL DEFAULT '',
  params_hash TEXT NOT NULL,
  module TEXT NOT NULL CHECK(module IN ('labs','backlinks','serp','llm')),
  status_code INTEGER NOT NULL, compression TEXT NOT NULL DEFAULT 'zstd', body BLOB NOT NULL,
  cost_microusd INTEGER NOT NULL DEFAULT 0 CHECK(cost_microusd >= 0), fetched_at TEXT NOT NULL,
  PRIMARY KEY (environment, endpoint, target, market, device, params_hash)
);
CREATE INDEX dfs_cache_module ON dfs_cache(module, fetched_at);
-- dfs_tasks: D4S-008
CREATE TABLE dfs_tasks (
  id INTEGER PRIMARY KEY, task_id TEXT UNIQUE, environment TEXT NOT NULL CHECK(environment IN ('live','sandbox')),
  endpoint TEXT NOT NULL, target TEXT NOT NULL, market TEXT NOT NULL DEFAULT '', device TEXT NOT NULL DEFAULT '',
  params_hash TEXT NOT NULL, mode TEXT NOT NULL CHECK(mode IN ('standard','priority')), posted_at TEXT NOT NULL,
  status TEXT NOT NULL CHECK(status IN ('posting','posted','fetched','failed','expired')), finished_at TEXT
);
CREATE INDEX dfs_tasks_open ON dfs_tasks(status, posted_at);
-- dfs_ranked_keywords: D4S-020 … 023, D4S-063
CREATE TABLE dfs_ranked_keywords (
  id INTEGER PRIMARY KEY, url_id INTEGER, address TEXT NOT NULL, keyword TEXT NOT NULL,
  location_code INTEGER NOT NULL, language_code TEXT NOT NULL, environment TEXT NOT NULL CHECK(environment IN ('live','sandbox')),
  origin TEXT NOT NULL CHECK(origin IN ('url','domain')), serp_item_type TEXT NOT NULL,
  rank_group INTEGER, rank_absolute INTEGER NOT NULL, search_volume INTEGER, etv REAL, cpc REAL,
  keyword_difficulty INTEGER, search_intent TEXT, serp_features TEXT, rank_change TEXT CHECK(rank_change IN ('new','up','down')),
  previous_position INTEGER, cannibalized INTEGER CHECK(cannibalized IN (0,1)), fetched_at TEXT NOT NULL,
  UNIQUE (address, keyword, location_code, language_code, environment, serp_item_type, rank_absolute)
);
CREATE INDEX dfs_ranked_keywords_url ON dfs_ranked_keywords(url_id);
CREATE INDEX dfs_ranked_keywords_keyword ON dfs_ranked_keywords(keyword, location_code, language_code);
-- dfs_serp_results: D4S-041 … 048
CREATE TABLE dfs_serp_results (
  id INTEGER PRIMARY KEY, engine TEXT NOT NULL CHECK(engine IN ('organic','ai_mode')), keyword TEXT NOT NULL,
  location TEXT NOT NULL, language_code TEXT NOT NULL, device TEXT NOT NULL CHECK(device IN ('desktop','mobile')),
  environment TEXT NOT NULL CHECK(environment IN ('live','sandbox')), depth INTEGER,
  item_index INTEGER NOT NULL, ref_index INTEGER NOT NULL DEFAULT 0, type TEXT NOT NULL,
  rank_group INTEGER, rank_absolute INTEGER, url TEXT, domain TEXT, title TEXT, source TEXT,
  placement TEXT CHECK(placement IN ('top_level','knowledge_graph')), async_not_loaded INTEGER NOT NULL DEFAULT 0 CHECK(async_not_loaded IN (0,1)),
  matched_url_id INTEGER, is_own_domain INTEGER NOT NULL DEFAULT 0 CHECK(is_own_domain IN (0,1)), fetched_at TEXT NOT NULL,
  UNIQUE (engine, keyword, location, language_code, device, environment, item_index, ref_index)
);
CREATE INDEX dfs_serp_results_match ON dfs_serp_results(matched_url_id);
-- dfs_backlinks: D4S-030 … 032
CREATE TABLE dfs_backlinks (
  target TEXT NOT NULL, level TEXT NOT NULL CHECK(level IN ('url','subdomain','domain')),
  rank_scale TEXT NOT NULL CHECK(rank_scale IN ('one_hundred','one_thousand')),
  environment TEXT NOT NULL CHECK(environment IN ('live','sandbox')), params_hash TEXT NOT NULL,
  backlinks INTEGER, backlinks_nofollow INTEGER, referring_domains INTEGER, referring_main_domains INTEGER,
  referring_domains_nofollow INTEGER, rank INTEGER, main_domain_rank INTEGER, spam_score INTEGER, broken_backlinks INTEGER,
  referring_ips INTEGER, referring_subnets INTEGER, first_seen TEXT,
  new_backlinks INTEGER, lost_backlinks INTEGER, new_referring_domains INTEGER, lost_referring_domains INTEGER, new_lost_since TEXT,
  tlds_json TEXT CHECK(tlds_json IS NULL OR json_valid(tlds_json)),
  link_types_json TEXT CHECK(link_types_json IS NULL OR json_valid(link_types_json)), fetched_at TEXT NOT NULL,
  PRIMARY KEY (target, level, rank_scale, environment, params_hash)
) WITHOUT ROWID;
-- dfs_llm: D4S-050 … 055; question/answer sind Fremdinhalte (D4S-010 Nr. 4)
CREATE TABLE dfs_llm (
  id INTEGER PRIMARY KEY,
  query_type TEXT NOT NULL CHECK(query_type IN ('domain','domain_source','page','keyword_domain','keyword_page','competitor','history','detail')),
  target TEXT NOT NULL, platform TEXT NOT NULL CHECK(platform IN ('all','google','chat_gpt')), market TEXT NOT NULL,
  environment TEXT NOT NULL CHECK(environment IN ('live','sandbox')), keyword TEXT NOT NULL DEFAULT '',
  item TEXT NOT NULL DEFAULT '', period TEXT NOT NULL DEFAULT '', row_no INTEGER NOT NULL DEFAULT 0, url_id INTEGER,
  mentions INTEGER, ai_search_volume INTEGER, is_total INTEGER NOT NULL DEFAULT 0 CHECK(is_total IN (0,1)),
  model TEXT, question TEXT, answer TEXT, source_rank INTEGER, first_seen TEXT, last_seen TEXT, fetched_at TEXT NOT NULL,
  UNIQUE (query_type, target, platform, market, environment, keyword, item, period, row_no)
);
CREATE INDEX dfs_llm_url ON dfs_llm(url_id);
-- dfs_cost_log: D4S-014; AI-013 summiert cost_microusd
CREATE TABLE dfs_cost_log (
  id INTEGER PRIMARY KEY, timestamp TEXT NOT NULL, module TEXT NOT NULL CHECK(module IN ('labs','backlinks','serp','llm')),
  endpoint TEXT NOT NULL, mode TEXT NOT NULL CHECK(mode IN ('live','standard','priority')),
  purpose TEXT NOT NULL CHECK(purpose IN ('data','probe')), targets INTEGER NOT NULL CHECK(targets >= 0),
  rows INTEGER CHECK(rows >= 0), reservation_microusd INTEGER NOT NULL CHECK(reservation_microusd >= 0),
  cost_microusd INTEGER NOT NULL CHECK(cost_microusd >= 0), status_code INTEGER,
  source TEXT NOT NULL CHECK(source IN ('api','sandbox')), task_id TEXT,
  over_reservation INTEGER NOT NULL DEFAULT 0 CHECK(over_reservation IN (0,1))
);
CREATE INDEX dfs_cost_log_module ON dfs_cost_log(module, timestamp);
-- (2) Social-Tab.
-- social_tags: TECH-320 … 322: eine Zeile je Meta-Element in Dokumentreihenfolge
CREATE TABLE social_tags (
  page_id INTEGER NOT NULL, position INTEGER NOT NULL, property TEXT NOT NULL, content TEXT NOT NULL, url TEXT,
  PRIMARY KEY (page_id, position)
) WITHOUT ROWID;
CREATE INDEX social_tags_url ON social_tags(url) WHERE url IS NOT NULL;
-- social_images: TECH-323: eine Zeile je abgerufener Bild-URL
CREATE TABLE social_images (
  url TEXT PRIMARY KEY, final_url TEXT, status_code INTEGER, status TEXT NOT NULL, content_type TEXT, format TEXT,
  size_bytes INTEGER CHECK(size_bytes >= 0), width INTEGER CHECK(width >= 0), height INTEGER CHECK(height >= 0), fetched_at TEXT NOT NULL
) WITHOUT ROWID;
-- (3) Bild-title (ONPAGE-182). title_present NULL = Zeile aus einer älteren Version, Zustand unbekannt.
ALTER TABLE image_instances ADD COLUMN title_present INTEGER CHECK(title_present IN (0,1));
ALTER TABLE image_instances ADD COLUMN title TEXT;
-- (4) KI: Detailgrund (AI-020), dekorative Bilder (AI-073), Zeilen ohne Preis (AI-013), Embeddings (INTEG-181, INTEG-183).
ALTER TABLE ai_answers ADD COLUMN status_detail TEXT;
ALTER TABLE ai_suggestions ADD COLUMN status_detail TEXT;
ALTER TABLE ai_suggestions ADD COLUMN decorative INTEGER CHECK(decorative IN (0,1));
ALTER TABLE ai_requests ADD COLUMN price_unknown INTEGER NOT NULL DEFAULT 0 CHECK(price_unknown IN (0,1));
-- ai_embeddings: Anbieter, Modell und Dimension gehören zum Schlüssel, damit ein Modellwechsel den früheren Satz behält
-- (INTEG-180, INTEG-188). Den Schlüssel ändert nur ein Neuaufbau; der Vektor steht zuletzt, damit die übrigen Spalten ohne
-- seine Überlaufseiten lesbar sind.
ALTER TABLE ai_embeddings RENAME TO ai_embeddings_v11;
CREATE TABLE ai_embeddings (
  url_id INTEGER NOT NULL REFERENCES urls(id) ON DELETE CASCADE,
  prompt_id TEXT NOT NULL, prompt_version TEXT NOT NULL, provider TEXT NOT NULL, model TEXT NOT NULL,
  dimensions INTEGER NOT NULL CHECK(dimensions > 0), input_hash TEXT NOT NULL,
  input_chars INTEGER CHECK(input_chars >= 0), truncated INTEGER CHECK(truncated IN (0,1)),
  vector BLOB NOT NULL CHECK(length(vector) = dimensions * 4),
  PRIMARY KEY (url_id, prompt_id, prompt_version, provider, model, dimensions)
) WITHOUT ROWID;
INSERT INTO ai_embeddings(url_id, prompt_id, prompt_version, provider, model, dimensions, input_hash, vector)
  SELECT url_id, prompt_id, prompt_version, provider, model, dimensions, input_hash, vector FROM ai_embeddings_v11;
DROP TABLE ai_embeddings_v11;
-- semantic_runs: letzte Rechnung je Embedding-Satz (INTEG-188). config_json = EmbeddingsConfig der Rechnung (Schwellen,
-- Regeln), inputs_hash = Fingerabdruck der verglichenen Vektoren; weicht eines davon heute ab, ist das Ergebnis veraltet.
CREATE TABLE semantic_runs (
  prompt_id TEXT PRIMARY KEY, prompt_version TEXT NOT NULL, provider TEXT NOT NULL, model TEXT NOT NULL,
  dimensions INTEGER NOT NULL CHECK(dimensions > 0), config_json TEXT NOT NULL CHECK(json_valid(config_json)),
  inputs_hash TEXT NOT NULL, computed_at TEXT NOT NULL
) WITHOUT ROWID;
-- semantic_results: Werte je URL (INTEG-181, INTEG-182); NULL = Teilfunktion aus oder kein Wert. similar_count zählt alle
-- Partner ab der Schwelle, auch wenn semantic_pairs wegen der Obergrenze je URL weniger enthält.
CREATE TABLE semantic_results (
  prompt_id TEXT NOT NULL, url_id INTEGER NOT NULL, closest_id INTEGER, score REAL,
  similar_count INTEGER CHECK(similar_count >= 0), relevance REAL,
  low_relevance INTEGER NOT NULL DEFAULT 0 CHECK(low_relevance IN (0,1)),
  PRIMARY KEY (prompt_id, url_id), CHECK((closest_id IS NULL) = (score IS NULL))
) WITHOUT ROWID;
-- semantic_pairs: Paare >= Schwelle, je Richtung eine Zeile, wie near_duplicates; rank = Platz des Partners in der
-- Detailansicht (INTEG-181, Nachtrag 22.12.2026: Gleichstände haben einen Rechenspielraum, der Wert allein ordnet nicht)
CREATE TABLE semantic_pairs (
  prompt_id TEXT NOT NULL, url_id INTEGER NOT NULL, other_id INTEGER NOT NULL, score REAL NOT NULL,
  rank INTEGER NOT NULL CHECK(rank >= 1),
  PRIMARY KEY (prompt_id, url_id, other_id)
) WITHOUT ROWID;

-- (5) q_urls.size_bytes (02 ONPAGE-012): derselbe Ausdruck wie `Size (bytes)` in os-analyze (tabs/internal.rs). Andere
-- Ressourcen als HTML und Bilder zeigen den Wert von `Content-Length`: aus dem gespeicherten Header, sonst aus dem Zusatzfakt
-- `http.content_length`. Ältere Dateien ohne beides: übertragene Bytes, bei abgeschnittener Antwort die gespeicherte Größe.
-- 0 nur, wenn bekannt ist, dass der Header fehlte; ganz zuletzt gilt das auch für eine bereinigte Kopie (12 CLOUD-011), in
-- der die Angaben fremder Hosts fehlen, der Crawl die Header aber gespeichert hat. Sonst unverändert gegenüber Schema 7.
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
                       LIMIT 1),
                     (SELECT e.v_int FROM url_ext_data e WHERE e.url_id = u.id
                         AND e.key_id = (SELECT id FROM ext_keys WHERE key = 'http.content_length')),
                     (SELECT 0 FROM http_headers h WHERE h.url_id = u.id AND h.direction = 'response' LIMIT 1),
                     (SELECT u.size_bytes FROM url_ext_data e WHERE e.url_id = u.id AND e.v_int = 1
                         AND e.key_id = (SELECT id FROM ext_keys WHERE key = 'crawl.truncated')),
                     u.transferred_bytes,
                     (SELECT 0 FROM crawl_meta WHERE key = 'response_headers_stored' AND value = '1')) END AS size_bytes,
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

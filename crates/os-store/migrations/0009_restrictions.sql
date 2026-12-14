-- OpenSpider Crawl-Datei, Schema v9: Abweisungszähler und Einschränkungen im Manifest (01 CRAWL-154, ergänzt OUT-233).
-- Bestehende Migrationen werden nie geändert; user_version setzt der Migrationsrahmen (schema.rs). Die Leseschnittstelle
-- wächst nur additiv, `read_api_version` und `manifest_version` bleiben 1: siebzehn neue Manifest-Schlüssel. `q_manifest`
-- wird dafür neu angelegt; alle bisherigen Zeilen bleiben Wort für Wort gleich (wie in 0008).
--
-- Die Werte bildet os-store (`restrictions`), wenn der Zustand des Crawls auf `Paused`, `Completed` oder `Failed` wechselt,
-- aus der Crawl-Datei und legt sie in `crawl_meta` ab; beim Wechsel auf `Running` entfernt es sie. Die Sicht liefert sie
-- nur außerhalb von `Running`. Die Migration setzt keinen Wert: In einer migrierten Datei einer älteren Version sind sie
-- NULL, bis der Crawl das nächste Mal endet oder pausiert. `hosts_given_up` bleibt NULL, solange CRAWL-149 fehlt.
--
-- Zwei Fakten der Seiten stehen bisher nur als Zusatzfakt in `url_ext` (`crawl.truncated`, `crawl.links_truncated`); ab
-- Schema 9 hält der Writer sie zusätzlich als URL-Flag fest (über den Index von `url_flags` auch in großen Dateien schnell
-- zu zählen). Für bestehende Zeilen trägt diese Migration die Flags einmal nach.

INSERT OR IGNORE INTO url_flags (url_id, flag, value)
SELECT d.url_id, 'body_truncated', NULL
  FROM url_ext_data d JOIN ext_keys k ON k.id = d.key_id
 WHERE k.key = 'crawl.truncated' AND d.v_int = 1;
INSERT OR IGNORE INTO url_flags (url_id, flag, value)
SELECT d.url_id, 'links_capped', NULL
  FROM url_ext_data d JOIN ext_keys k ON k.id = d.key_id
 WHERE k.key = 'crawl.links_truncated' AND d.v_int = 1;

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
UNION ALL SELECT 'restricted', (SELECT value FROM rs WHERE key = 'restricted');

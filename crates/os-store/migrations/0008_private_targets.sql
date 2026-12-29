-- OpenSpider Crawl-Datei, Schema v8: Manifest-Schlüssel des Zielschutzes (06 OUT-275, ergänzt OUT-233/OUT-234).
-- Bestehende Migrationen werden nie geändert; user_version setzt der Migrationsrahmen (schema.rs). Die Leseschnittstelle
-- wächst nur additiv, `read_api_version` bleibt 1: zwei neue Manifest-Schlüssel. `q_manifest` wird dafür neu angelegt; alle
-- bisherigen Zeilen bleiben Wort für Wort gleich (wie in 0007).
--
--   `private_targets` – `block`, wenn jeder Lauf dieses Crawls unter Zielschutz stand (gleich über welche Oberfläche),
--     sonst `allow`.
--   `private_targets_exceptions` – `1`, wenn in mindestens einem Lauf eine Positivliste galt, sonst `0`. Die Hostnamen der
--     Positivliste stehen nirgends in der Datei.
--
-- Beide Werte pflegen os-store (beim Anlegen) und die Engine (zu Beginn jedes Laufs) in `crawl_meta`; die Migration setzt
-- sie nicht. In einer migrierten Datei einer älteren Version bleiben sie deshalb unbekannt (NULL), bis der nächste Lauf
-- sie schreibt; dabei gilt der frühere Lauf als `allow` (Klärung 8).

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
    WHERE u.url = (SELECT value FROM m WHERE key = 'start_url') AND u.in_tables = 1 AND u.state = 'done')
UNION ALL SELECT 'private_targets', (SELECT value FROM m WHERE key = 'private_targets')
UNION ALL SELECT 'private_targets_exceptions', (SELECT value FROM m WHERE key = 'private_targets_exceptions');

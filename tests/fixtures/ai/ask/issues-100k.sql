-- Ergänzt crawl.sql um 100.000 Seiten mit je 20 Links und 3 Bildern, 5.000 Fehlerseiten und 15.000 Bilder (Benchmark zu
-- q_issues, AI-100). Die IDs beginnen bei 1.000.001.
WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i + 1 FROM n WHERE i < 100000)
INSERT INTO urls (id, url, address, origin, is_internal, in_tables, state, discovered_via, crawl_depth, folder_depth,
  url_length, crawl_timestamp, status_code, status, content_type, content_class, size_bytes, transferred_bytes,
  response_time_ms, title_1, title_count, meta_desc_1, h1_1, h2_1, word_count, indexability)
SELECT 1000000 + i, 'https://shop.example/p/' || i, 'https://shop.example/p/' || i, 'https://shop.example', 1, 1, 'done',
  'link', 1 + i % 9, 2, 30, '2026-12-01T10:00:00.000Z', 200, 'OK', 'text/html; charset=utf-8', 'HTML', 10000 + i % 90000,
  4000, 50 + i % 3000,
  CASE WHEN i % 17 = 0 THEN NULL WHEN i % 10 = 0 THEN 'Produkt' ELSE 'Produkt mit Namen ' || i END,
  CASE WHEN i % 17 = 0 THEN 0 ELSE 1 END,
  CASE WHEN i % 4 = 0 THEN NULL ELSE 'Beschreibung des Produkts ' || i END,
  CASE WHEN i % 5 = 0 THEN NULL ELSE 'Produkt ' || i END, 'Details', 100 + i % 900, 'Indexable'
FROM n;
WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i + 1 FROM n WHERE i < 20000)
INSERT INTO urls (id, url, address, origin, is_internal, in_tables, state, discovered_via, crawl_depth, folder_depth,
  url_length, crawl_timestamp, status_code, status, content_type, content_class, size_bytes, response_time_ms,
  indexability, indexability_status)
SELECT 1100000 + i, 'https://shop.example/x/' || i, 'https://shop.example/x/' || i, 'https://shop.example', 1, 1, 'done',
  'link', 3, 2, 30, '2026-12-01T10:00:00.000Z',
  CASE WHEN i <= 5000 THEN 404 ELSE 200 END, CASE WHEN i <= 5000 THEN 'Not Found' ELSE 'OK' END,
  CASE WHEN i <= 5000 THEN 'text/html' ELSE 'image/png' END, CASE WHEN i <= 5000 THEN 'HTML' ELSE 'Images' END, i * 20, 60,
  CASE WHEN i <= 5000 THEN 'Non-Indexable' ELSE 'Indexable' END, CASE WHEN i <= 5000 THEN 'Client Error' END
FROM n;
WITH RECURSIVE k(j) AS (VALUES(1) UNION ALL SELECT j + 1 FROM k WHERE j < 20)
INSERT INTO links (source_id, target_id, target_raw, link_type, position, anchor, follow, link_position)
SELECT u.id, 1000001 + (u.id * j * 7919) % 105000, '/l', 'Hyperlink', j,
  CASE WHEN j = 7 THEN '' ELSE 'zum Produkt ' || j END, 1, CASE WHEN j < 5 THEN 'Navigation' ELSE 'Content' END
FROM urls u, k WHERE u.id BETWEEN 1000001 AND 1100000;
WITH RECURSIVE k(j) AS (VALUES(1) UNION ALL SELECT j + 1 FROM k WHERE j < 3)
INSERT INTO image_instances (page_id, image_id, src_raw, source, alt_present, alt, alt_len, position, resolved,
  link_position, origin, title_present)
SELECT u.id, 1105001 + (u.id * j) % 15000, '/b.png', 'img', j <> 2, CASE WHEN j <> 2 THEN 'Bild' END,
  CASE WHEN j <> 2 THEN 4 END, j, 'https://shop.example/b.png', 'Content', 'HTML', 0
FROM urls u, k WHERE u.id BETWEEN 1000001 AND 1100000;
CREATE TEMP TABLE target AS SELECT target_id, count(*) AS links, count(DISTINCT source_id) AS pages FROM links GROUP BY 1;
CREATE UNIQUE INDEX temp.target_id ON target(target_id);
UPDATE url_counters SET
  inlinks = coalesce((SELECT links FROM target WHERE target_id = url_id), 0),
  unique_inlinks = coalesce((SELECT pages FROM target WHERE target_id = url_id), 0),
  outlinks = CASE WHEN url_id <= 1100000 THEN 20 ELSE 0 END,
  unique_outlinks = CASE WHEN url_id <= 1100000 THEN 20 ELSE 0 END
WHERE url_id > 1000000;
DROP TABLE target;

-- 20 gespeicherte Beispielabfragen zu den Testfragen in questions.json (08 AI-100, AI-101); je Zeile eine Abfrage,
-- Zeile n gehört zur Frage n.
SELECT address, inlinks FROM q_urls WHERE is_internal = 1 AND indexability = 'Indexable' AND address LIKE '%/produkt/%' AND inlinks < 3 AND h1_1 IS NULL ORDER BY address
SELECT count(*) AS urls FROM q_urls WHERE is_internal = 1 AND crawled = 1
SELECT address, status_code FROM q_urls WHERE status_code = 404 ORDER BY address
SELECT source_address, target_address, anchor FROM q_links WHERE target_status_code BETWEEN 400 AND 599 ORDER BY source_address, target_address
SELECT title_1, count(*) AS pages FROM q_urls WHERE is_internal = 1 AND title_1 IS NOT NULL GROUP BY title_1 HAVING count(*) > 1 ORDER BY title_1
SELECT address FROM q_urls WHERE is_internal = 1 AND content_type LIKE 'text/html%' AND status_code = 200 AND meta_description_1 IS NULL ORDER BY url_id
SELECT address, response_time FROM q_urls WHERE response_time IS NOT NULL ORDER BY response_time DESC, address LIMIT 10
SELECT status_code, count(*) AS urls FROM q_urls GROUP BY status_code ORDER BY status_code
SELECT address, redirect_url, redirect_type FROM q_urls WHERE redirect_url IS NOT NULL ORDER BY address
SELECT address, word_count FROM q_urls WHERE indexability = 'Indexable' AND word_count < 200 ORDER BY word_count, address
SELECT address, indexability_status FROM q_urls WHERE is_internal = 1 AND indexability = 'Non-Indexable' ORDER BY address
SELECT source_address, target_address FROM q_links WHERE type = 'Hyperlink' AND trim(coalesce(anchor, '')) = '' ORDER BY target_address
SELECT count(*) AS nofollow_links FROM q_links WHERE follow = 0
SELECT target_address, count(*) AS links FROM q_links l JOIN q_urls u ON u.url_id = l.target_url_id WHERE u.is_internal = 0 GROUP BY target_address ORDER BY target_address
SELECT crawl_depth, count(*) AS pages FROM q_urls WHERE is_internal = 1 AND content_type LIKE 'text/html%' GROUP BY crawl_depth ORDER BY crawl_depth
SELECT address, size_bytes FROM q_urls WHERE content_type LIKE 'image/%' ORDER BY size_bytes DESC, address LIMIT 20
SELECT address, inlinks, unique_inlinks FROM q_urls WHERE address LIKE '%/produkt/%' ORDER BY inlinks DESC, address LIMIT 5
WITH p AS (SELECT CASE WHEN address LIKE '%/blog/%' THEN 'blog' ELSE 'product' END AS section, word_count FROM q_urls WHERE address LIKE '%/blog/%' OR address LIKE '%/produkt/%') SELECT section, count(*) AS pages, round(avg(word_count), 1) AS avg_words FROM p GROUP BY section ORDER BY section
SELECT link_position, count(*) AS links FROM q_links GROUP BY link_position ORDER BY link_position
SELECT "column", type FROM q_columns WHERE "view" = 'q_links' ORDER BY "column"

-- Ergänzt crawl.sql um Zeilen für die übrigen Sichten aus AI-100: Bilder, Segmente, Hreflang, Weiterleitung mit Ziel,
-- strukturierte Daten, KI-Antworten und Integrationsdaten.
UPDATE urls SET redirect_target_id = 101 WHERE id = 2;
INSERT INTO image_instances (page_id, image_id, src_raw, source, alt_present, alt, alt_len, width_attr, position, resolved,
  link_position, origin, title_present, title) VALUES
 (1, 4, '/logo.png', 'img', 1, 'Logo', 4, '200', 1, 'https://shop.example/logo.png', 'Navigation', 'HTML', 1, 'Zur Startseite'),
 (101, 4, '/logo.png', 'img', 0, NULL, NULL, NULL, 1, 'https://shop.example/logo.png', 'Content', 'HTML', 0, NULL),
 (101, NULL, 'fehlt.png', 'img', 1, '', 0, NULL, 2, 'https://shop.example/produkt/fehlt.png', 'Content', 'HTML', 0, NULL);
INSERT INTO crawl_meta (key, value) VALUES ('segments.definitions',
 '{"list":[{"id":"a","name":"Produkte","color":"#1E88E5","order":0},{"id":"b","name":"Blog","color":"#43A047","order":1}]}');
INSERT INTO url_segments (url_id, segment_id) VALUES (101, 0), (102, 0), (201, 1);
INSERT INTO hreflang (url_id, source, position, code_raw, code_norm, code_valid, invalid_reason, href_raw, url, target_id, in_head)
VALUES
 (1, 'html', 1, 'de', 'de', 1, NULL, '/', 'https://shop.example/', 1, 1),
 (1, 'http', 1, 'xx-YY', 'xx-yy', 0, 'unknown language', '/weg', 'https://shop.example/weg', 3, 0),
 (1, 'html', 2, 'fr', 'fr', 1, NULL, 'https://shop.example/fr', 'https://shop.example/fr', NULL, 1);
INSERT INTO sd_items (id, url_id, format, type_path, json) VALUES
 (1, 101, 'JSON-LD', 'Product', '{"name":"Produkt 1","offers":{"price":"9.90"}}'),
 (2, 201, 'Microdata', 'Article', '{"headline":"Blog 1"}');
INSERT INTO sd_issues (url_id, item_id, validation, feature, severity, property, code) VALUES
 (101, 1, 'google', 'product', 'error', 'image', 'missing'),
 (101, 1, 'google', 'product', 'warning', 'brand', 'missing'),
 (101, 1, 'schema', NULL, 'warning', 'offers', 'type');
INSERT INTO ai_questions (id, version, definition_json) VALUES ('thema', '1', '{}');
INSERT INTO ai_answers (url_id, question_id, question_version, answer_json, raw_confidence, source, model, status) VALUES
 (201, 'thema', '1', '{"value":"Ratgeber"}', 0.9, 'model', 'mock', 'ok');
INSERT INTO api_values (url_id, source, metric, level, v_real, v_text, fetched_at) VALUES
 (101, 'gsc', 'clicks', 'url', 42.0, NULL, '2026-12-01T11:00:00.000Z'),
 (101, 'gsc', 'coverage', 'url', NULL, 'Indexed', '2026-12-01T11:00:00.000Z');

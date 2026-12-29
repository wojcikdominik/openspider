# Fixture der unabhängigen Abnahme M4-F02b

Nur aus der Spec abgeleitet (05 UI-004, Nachtrag 29.11.2026, K4-89; 08 AI-121, AI-123).

* `site/` – virtueller Host `f-ai.test` (os-testsite, `hosts/<host>/`): Startseite, `seite.html`,
  `intern/geheim.html` (Grundmenge des Tabs „AI Search“: drei interne HTML-URLs), `robots.txt` mit
  `GPTBot` gesperrt für `/intern/` (Auswertung AI-121), `llms.txt` ohne H1 (`missing_h1` → `Invalid llms.txt`)
  mit einem Link auf eine fehlende Seite (`llms.txt With Broken Links`).
* `crawls/previous.ospider`, `crawls/current.ospider` – zwei Crawls dieser Site, in der App bei eingeschaltetem
  Schalter „KI (Vorschau)“ mit Crawl-Analyse und `ai.searchRun` (Zugriff auswerten, llms.txt prüfen) erzeugt;
  Profil mit `ai.enabled = true` und dem Segment `Alle`. `current` hat eine Seite mehr (`neu.html`). Erzeugt mit
  `cargo test -p os-app --test acceptance_f02b_app -- --ignored regenerate_fixture_crawls`. Tests arbeiten nur
  auf Kopien.
* Nachtrag S2 (14.12.2026, 06 OUT-276): Beide Crawl-Dateien sind von Schema 6 auf 7 migriert – nur die Schritte der
  Migration beim Öffnen (`0007_read_views.sql`, `PRAGMA user_version = 7`, `crawl_meta.schema_version = 7`), sonst
  unverändert. Grund: MCP und Nur-Lesen öffnen eine Datei einer älteren Schemaversion nicht (`MigrationRequired`).
* Nachtrag S1d (14.12.2026, 06 OUT-275): Beide Crawl-Dateien sind von Schema 7 auf 8 migriert, ebenso
  `tests/fixtures/ai/log/e2e/log.ospider`, `tests/fixtures/ai/suggest/e2e/suggest.ospider` und
  `tests/fixtures/ai/v01-acceptance/e2e/v01-states.ospider` – durch Öffnen mit dem im Worktree gebauten
  `openspider --load-crawl <datei>` (Migration beim Öffnen: `0008_private_targets.sql`, `PRAGMA user_version = 8`,
  `crawl_meta.schema_version = 8`), sonst unverändert (Vergleich per `iterdump`). Die Schlüssel `private_targets` und
  `private_targets_exceptions` fehlen wie in jeder migrierten Datei (Manifest `NULL`).
* Nachtrag S3 (14.12.2026, 01 CRAWL-154): Dieselben fünf Crawl-Dateien sind von Schema 8 auf 9 migriert – durch Öffnen
  mit dem im Worktree gebauten `openspider --load-crawl <datei>` (Migration beim Öffnen: `0009_restrictions.sql`,
  `PRAGMA user_version = 9`, `crawl_meta.schema_version = 9`), sonst unverändert (Vergleich per `iterdump`: nur
  `schema_version` und `q_manifest`). Die Abweisungszähler fehlen wie in jeder migrierten Datei (Manifest `NULL`).
* Nachtrag S2b (22.12.2026, 06 OUT-277): Dieselben fünf Crawl-Dateien sind von Schema 9 auf 10 migriert –
  mit Python-`sqlite3` in einer Transaktion dieselben Schritte wie beim Öffnen (`0010_site_file_views.sql`,
  `PRAGMA user_version = 10`, `crawl_meta.schema_version = 10`), sonst unverändert (Vergleich per `iterdump`: nur
  `schema_version`, die Spalte `sitemaps.final_url` (`NULL`) und die Sichten `q_robots_files`, `q_sitemaps`,
  `q_sitemap_urls` und `q_columns`).
* Nachtrag S45-0 (22.12.2026, 01 CRAWL-153): Dieselben fünf Crawl-Dateien sind auf dieselbe Weise von Schema 10 auf 11
  migriert (`0011_trap_evidence.sql`), sonst unverändert (Vergleich aller Tabellen und Schemaobjekte: nur
  `schema_version`, die leere Tabelle `trap_evidence` und die Sichten `q_trap_evidence`, `q_manifest` und `q_columns`).
* Nachtrag M4-R0a (22.12.2026, docs/plan/M4.md 4.7.1): Dieselben fünf Crawl-Dateien sind auf dieselbe Weise von Schema 11
  auf 12 migriert (`0012_bundle_1_2.sql`), sonst unverändert (Vergleich aller Tabellen, Sichten, Indizes und Trigger: nur
  `schema_version`, zwölf leere Tabellen mit ihren Indizes und acht neue Spalten, neuer Schlüssel der leeren Tabelle `ai_embeddings`, `NULL` bzw. `price_unknown = 0`).

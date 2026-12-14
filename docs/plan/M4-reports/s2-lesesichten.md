# S2 Lesesichten für Quelltext und Antwort-Header (06 OUT-276) – Bauerbericht

Stand 14.12.2026, Zweig `paket/s2-lesesichten` (Basis `d9c13a7b`). Umgesetzt: OUT-276 vollständig mit den Verweisen in
OUT-233/OUT-234; Schema 7 (`0007_read_views.sql`), `READ_API_VERSION` bleibt 1.

**Alle Exit-Codes unten stammen aus dem eigenen Zielverzeichnis `$B/target-s2`** auf dem Build-Rechner
(Korrektur des Orchestrators: `$B/target-server` war unzuverlässig, Ergebnisse von dort sind verworfen).

## Akzeptanzkriterien → Tests

Abkürzungen: **E** = `crates/os-engine/tests/read_views_out276.rs`, **S** = `crates/os-store/tests/read_api_page_views.rs`,
**C** = `crates/os-cli/tests/read_views_out276.rs`, **V** = `crates/os-store/tests/read_api_views.rs`,
**R** = `crates/os-store/src/readonly_sql.rs` (Modultest). Alle tragen `// spec: OUT-276`.

| # | Kriterium | Test |
|---|---|---|
| 1 | `out-basic-site` mit „HTML speichern“: genau eine Zeile je HTML-Antwort, Body byte-gleich, auch bei gzip/br | E `stored_html_and_response_headers_are_readable_through_the_views` (Menge `q_page_html` = HTML-Antworten in `q_urls`; Vergleich mit Fixture-Datei bzw. Route-Body nach Platzhaltern; `/about.html` gzip, `/faq.html` br) |
| 2 | `encoding` je Fall, nie `NULL` | E (UTF-8 über Header → `UTF-8`, `ISO-8859-1` → `windows-1252`, nur Meta `koi8-r` → `KOI8-R`, ohne Angabe ASCII → `UTF-8`) |
| 3 | Einzelner Frame, Kopf ohne zstd-Bibliothek, `body_bytes` gesetzt, leer = 0 | S `newly_written_bodies_are_single_frames_that_name_their_content_size`; E (jede Zeile, `/s2/empty.html`); Python-Leser `frame_header` (C) |
| 4 | Dekomprimieren mit der Projektbibliothek und Python-zstd; alter Frame im Strom mit Obergrenze | S (zstd-Crate, `read_api::decode_page_body`), S `files_of_schema_5_and_6_…`, C `older_files_without_the_views_…` (Python, `--max-body-bytes`), C `the_python_reader_reads_both_views_…` |
| 5 | Große Seite: `truncated = 1`, `body_bytes` = gespeicherte Länge, sonst 0 | E (`/s2/big.html`, 200 000 Byte, „Max. Seitengröße“ 64 KB); S (Flag 1/0) |
| 6 | Rendering: Sicht bleibt roher Quelltext, unterscheidet sich vom DOM | E `with_javascript_rendering_the_view_keeps_the_raw_source` (`crawl-m2-render`, `/`) |
| 7 | Header-Zeilen klein, zwei `link` in Antwortreihenfolge, `location` bei Weiterleitung | E (`/s2/headers.html`, `/s2/a`, `/s2/b`); S `response_headers_are_lowercase_…` |
| 8 | `Set-Cookie`/`Set-Cookie2` fehlen; Basic-Anmeldung aus dem Schlüsselspeicher; Suche nach Geheimnis und Anmeldedaten 0 Treffer | E (Route `/s2/secure.html` 401→200, Request-Log zeigt `Authorization`; Suche über alle Textspalten aller `q_`-Sichten und alle dekomprimierten Bodys nach Cookie-Geheimnis, Header-Testwerten, Kennwort und Basic-Token) |
| 9 | `x-api-key` `<redacted>`, `etag` mit Wert, je Name der festen Liste ein Fall | E, S |
| 10 | Manifest Start-URL: 200/OK, robots → 0/„Blocked by Robots.txt“, nicht erreichbar → 0 + Statustext, Listenmodus `NULL`, andere Schreibweise | E `stored_html_…` (200/OK), E `the_manifest_names_the_status_of_the_start_url` (Host `Start.TEST`, Port 80; robots; geschlossener Port); S `the_start_url_status_comes_from_the_start_row_…` (auch Listenmodus, unbearbeitet) |
| 11 | Schalter aus → Sichten vorhanden und leer, Flags 0 | E `with_both_switches_off_…`; S `the_storage_flags_follow_the_configuration_…` (alle vier Kombinationen, Änderung der Konfiguration) |
| 12 | Aus Schema 5/6 migriert: Sichten lesbar, `body_bytes`/`truncated`/Flags `NULL`; nicht migriert: kein `html_stored`, Leser meldet ohne Absturz | S `files_of_schema_5_and_6_with_stored_html_are_readable_after_migration`; C `older_files_…` |
| 13 | Kette `/a`→`/b`→`/c`, auch Nicht-ASCII in Host und Pfad; `location` an a und b; `q_page_html` nur für c | E (`/s2/a`→`/s2/b`→`/s2/c.html`; `/s2/idn` → `http://bücher.test/s2/zielé`) |
| 14 | Weiterleitung mit HTML-Body und 404-Seite je eine Zeile | E (`/s2/moved`, `/missing.html`) |
| 15 | `q_columns` beschreibt beide Sichten, `BLOB` nur für `body`; Goldens nur ergänzt; Typ-Test und Leser lassen BLOB genau dort zu | V `every_required_column_…`, V `the_golden_of_all_views_…`, S `the_ai_query_allowlist_…` (`type_allowed`), Goldens `tests/golden/out-m2-read-api/*.q.txt`, Python `type_allowed` |
| 16 | Beispielleser liest beide Sichten ohne OpenSpider-Code, dekomprimiert, prüft gegen Fixture, auch neben laufendem Crawl | C `the_python_reader_reads_both_views_…` (`--expect-body` für die Startseite), C `the_python_reader_reads_the_raw_views_next_to_a_running_crawl` |
| 17 | KI-Abfrage: Sichten nicht im Schema, Abfrage nach AI-102 abgewiesen, Mitschnitt ohne Header/Quelltext | R `the_ai_query_allowlist_rejects_both_raw_content_views` (Positivliste `read_api::AI_QUERY_VIEWS`); S `the_ai_query_allowlist_offers_neither_raw_content_view`. **Mitschnitt nicht prüfbar**, siehe Abweichungen |

## Sichten und Manifest (Definition in `crates/os-store/migrations/0007_read_views.sql`)

- **Tabelle `page_html`:** zwei neue Spalten `body_bytes INTEGER`, `truncated INTEGER` (ältere Zeilen `NULL`). Der Schreiber
  (`writer_m2::write_page_html`) komprimiert jetzt mit `zstd::bulk::compress` (Stufe 3): ein Frame mit Inhaltsgröße im
  Kopf, ohne Wörterbuch, auch für einen leeren Body (`FCS = 0`). `PageHtml` (os-model) trägt `truncated` aus dem Abruf.
- **`q_page_html`:** `url_id`, `address`, `encoding`, `compression` (`'none'` für `NULL` in alten Zeilen, sonst der
  gespeicherte Wert), `body_bytes`, `truncated`, `CAST(body AS BLOB) AS body`; `page_html JOIN urls` mit
  `in_tables = 1` (wie `q_urls`).
- **`q_response_headers`:** `url_id`, `address`, `position`, `lower(name)`, `value` (für die feste Liste `<redacted>`) aus
  `http_headers` mit `direction = 'response'`, ohne `set-cookie`/`set-cookie2`, `in_tables = 1`.
- **`q_manifest`** neu angelegt, alle bisherigen Zeilen Wort für Wort, dazu `html_stored`, `response_headers_stored`
  (aus `crawl_meta`, gepflegt in `meta::stamp_store_flags` beim Anlegen und bei `set_config`, **nicht** bei der Migration)
  und `start_url_status_code`/`start_url_status` (Zeile in `urls` mit `url = crawl_meta.start_url`, `in_tables = 1`,
  `state = 'done'`; sonst `NULL`).
- **`q_urls`** neu angelegt, unverändert bis auf `redirect_url`: die `address` der Zielzeile, wenn es sie gibt, sonst der
  gespeicherte Wert (siehe Abweichung 1).
- **`q_columns`**: alle 58 bisherigen Zeilen unverändert, 12 neue am Ende; Typ `BLOB` nur für `q_page_html.body`.
- **os-store API** (`read_api.rs`): `VIEWS` um beide Sichten ergänzt, `RAW_CONTENT_VIEWS`, `AI_QUERY_VIEWS` (Positivliste
  für AI-102), `BLOB_COLUMN`, `REDACTED_RESPONSE_HEADERS`, `MANIFEST_KEYS` um die vier Schlüssel, `type_allowed`,
  `decode_page_body` (Strom mit Obergrenze, `none`/`zstd`, unbekannt → Fehler). `SCHEMA_VERSION = 7`.

## Befehle und Exit-Codes (Build-Rechner, `CARGO_TARGET_DIR=$B/target-s2`, je Befehl eine Sperre)

Schlussdurchgang nach dem letzten Code-Stand (Commits `8cced002` … `c3597c91`):

| Befehl | Exit-Code |
|---|---|
| `cargo fmt --all --check` | 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 (nach `cargo fmt --all`, letzter Code-Stand) |
| `cargo test -p os-store -- --skip zeitbudget::` | 0 (59 Testziele ok) |
| `cargo test -p os-engine --lib -- --skip zeitbudget::` | 0 (133 Tests) |
| `cargo test -p os-engine --test read_views_out276 -- --skip zeitbudget::` (einziger berührter Engine-Integrationstest) | 0 (4 Tests, einschließlich Rendering mit Chromium) |
| `cargo build -p os-cli --bin openspider` | 0 |
| `cargo test -p os-cli -- --skip zeitbudget::` | 0 (65 Testziele ok) |
| `cargo test -p os-mcp -- --skip zeitbudget::` | 0 (34 Testziele ok) |
| `cargo test -p os-app --test compat_archive --test crawl_cmd_open --test acceptance_f02b_app --test ai_log --test ai_suggest_v01 --test acceptance_v01_e2e_fixture -- --skip zeitbudget::` | 0 |
| `cargo test -p os-analyze --test compare_classify -p os-loadtest --test gen_ui_large_fixture -- --skip zeitbudget::` | 0 |

Zwischenläufe (nicht gewertet) haben die Fehlschläge gezeigt, die unten unter „Tests anderer Stellen“ und
„Abweichungen“ behandelt sind. Goldens wurden mit `UPDATE_GOLDEN=1` je Einzeltest erzeugt und vor dem Commit geprüft.

Lokal (Mac, kein cargo): `node --test --test-name-pattern="every archived schema seed" tests/fixtures/migrations/node/archive.test.mjs`
→ 0; `python3.14 -I scripts/ci/read_api_smoke.py <v6-Datei nach 0007> --expect-body …` mit `OPENSPIDER_REQUIRE_ZSTD=1`
→ 0 (3 Frames ohne Inhaltsgröße im Strom dekomprimiert, byte-gleich), mit `--max-body-bytes 100` → 1.

## Geänderte Dateien

- Migration/Store: `crates/os-store/migrations/0007_read_views.sql` (neu), `crates/os-store/src/{schema,read_api,meta,open,writer_m2,readonly_sql}.rs`.
- Modell/Engine: `crates/os-model/src/write.rs` (`PageHtml.truncated`), `crates/os-engine/src/{worker,writer_thread}.rs`.
- Neue Tests: `crates/os-store/tests/read_api_page_views.rs`, `crates/os-engine/tests/read_views_out276.rs`,
  `crates/os-cli/tests/read_views_out276.rs`, Modultest in `readonly_sql.rs`.
- Fixtures: `tests/fixtures/out-read-views/` (Zusatzantworten zu `out-basic-site`, das selbst unverändert bleibt),
  `tests/fixtures/crawl-files/{schema-v5-html,schema-v6-html}.ospider` + `html-store-site/` (echte Crawls von
  1.0.0-beta.1 und 1.1.1, Erzeugung im README), `tests/fixtures/migrations/schema-v7/` (`generate.py --only-schema 7`).
- Beispielleser `scripts/ci/read_api_smoke.py`; CI `.github/workflows/linux-core.yml` (Schritt read-api-smoke: Python 3.14
  über `actions/setup-python` (gleicher gepinnter Stand wie in `install-test.yml`), `OPENSPIDER_REQUIRE_ZSTD=1`, zusätzlich
  `--test read_views_out276`). **Wahl:** `compression.zstd` aus der Standardbibliothek von Python 3.14, kein Paket.
- Handbuch `docs/handbook/src/architecture/crawl-file.md` (einzige Nutzerdoku mit `q_manifest` außerhalb Spec/Plan).

## Goldens

`tests/golden/out-m2-read-api/{paused-crawl,out-basic-site,out-basic-site.m2}.q.txt`: nur neue Zeilen (vier
Manifest-Schlüssel an ihrer sortierten Stelle, zwölf `q_columns`-Zeilen am Ende) – und je eine geänderte bestehende
Zeile `schema_version|6` → `schema_version|7`, die mit jeder Schemaerhöhung wechselt. Abschnitte für die neuen Sichten
sind nicht ergänzt (OUT-276 verlangt nur Manifest und `q_columns`). Der Vergleich „neue Datei = migrierte v2-Datei“ in
`read_api_views.rs` vergleicht jetzt mit der Ersetzung `html_stored|0` → `|NULL` und `response_headers_stored|0` → `|NULL`
(von OUT-276 so verlangt), sonst unverändert streng.

## Tests anderer Stellen, die wegen der Schemaversion angepasst sind

| Datei | Änderung | Grund |
|---|---|---|
| `crates/os-store/tests/compat_archive.rs` | `SCHEMA_VERSION == 7`, Schleife bis 7, Fremd-WAL-Test auf `schema-v7` | Archivregel: je Schema eine Fixture |
| `crates/os-store/tests/acceptance_f01_ai_schema.rs` | 6 → 7 (Konstante, `user_version` nach Anlage/Migration, `schema_version`) | Migration läuft bis zum aktuellen Schema |
| `crates/os-store/tests/acceptance_k10_requests.rs` | `SCHEMA_VERSION == 7` | festgeschriebene Version |
| `crates/os-store/src/ai/tests.rs` | `user_version` 6 → 7 (zwei Stellen) | dito |
| `crates/os-store/tests/schema_v3_tables.rs` | Sichtenliste um `q_page_html`, `q_response_headers` | neue Sichten |
| `crates/os-store/tests/read_api_manifest.rs` | migrierte v1/v2: vier neue Schlüssel `NULL` (nur ergänzt) | OUT-276 |
| `crates/os-store/tests/read_api_views.rs` | Pflichtspalten der neuen Sichten, Typregel mit BLOB, Golden-Vergleich wie oben | OUT-276 |
| `crates/os-app/tests/compat_archive.rs` | Schleife `1..=7` | Archivregel |
| `tests/fixtures/migrations/node/archive.test.mjs` | `currentSchemaVersion() == 7`, Seeds 5–7 | dito |
| `tests/fixtures/ai/f02b-acceptance/crawls/*.ospider`, `tests/fixtures/ai/{log,suggest,v01-acceptance}/e2e/*.ospider` | von Schema 6 auf 7 migriert (nur `0007`, `user_version`, `schema_version`; Inhalt per `iterdump` gleich einer sauberen Migration der eingecheckten Datei) | `acceptance_f02b_cli` scheiterte: MCP-Export und Nur-Lesen öffnen Schema 6 nicht (`MigrationRequired`); die os-app- und os-mcp-Tests auf denselben Dateien ebenso. Tests selbst unverändert. Die e2e-Dateien der App (Playwright) sind nicht lokal geprüft |

Zusätzlich gelaufen und grün (ohne Änderung): os-app `crawl_cmd_open`, `acceptance_f02b_app`, `ai_log`, `ai_suggest_v01`,
`acceptance_v01_e2e_fixture`; os-analyze `compare_classify`; os-loadtest `gen_ui_large_fixture`.

## Abweichungen und Unklarheiten der Spec

1. **`q_urls.redirect_url` geändert (Anzeigeform).** Gespeichert ist das Weiterleitungsziel normalisiert (`urls.url`,
   Punycode/Prozentkodierung), `address` in Anzeigeform. Das Kriterium „`redirect_url` zeichengleich mit `address` … auch
   für Nicht-ASCII in Pfad und Hostnamen“ war damit verletzt (`http://xn--bcher-kva.test/s2/ziel%C3%A9` gegen
   `http://bücher.test/s2/zielé`). `0007` legt `q_urls` neu an und nennt die `address` der Zielzeile, wenn es sie gibt.
   Für reine ASCII-Adressen ändert sich kein Wert (Goldens unverändert); für IDN-/Nicht-ASCII-Ziele ist das eine
   Wertänderung einer bestehenden Spalte. Der Export „Internal:All“ (Spalte Redirect URL) bleibt beim gespeicherten Wert –
   ob er folgen soll, entscheidet die Spec. Die Beschreibung der Spalte in `q_columns` ist unverändert.
2. **Fixture `crawl-big-page` gibt es nicht.** Ersatz: Route `/s2/big.html` (200 000 Byte) mit „Max. Seitengröße“ 64 KB.
3. **„Mitschnitt der Anfragen an den Fixture-Anbieter“ (KI-Abfrage) nicht prüfbar:** „Frag den Crawl“ (AI-100) ist
   bisher nur ein Stub (`ai.askRun`), es gibt kein angebotenes Schema und keine Anfrage an einen Anbieter. Umgesetzt ist
   die Positivliste `read_api::AI_QUERY_VIEWS` (ohne beide Sichten) und der Test, dass der Sandkasten mit dieser Liste
   jede Abfrage auf die Sichten und ihre Tabellen abweist (Meldung „access … is prohibited“ bzw. „not authorized“). Wer
   AI-100 baut, muss diese Liste verwenden.
4. **Anmeldedaten im Treffer-Test:** Der Benutzername steht als Teil der Konfiguration in `q_config` (kein Geheimnis). Gesucht
   wird nach Kennwort, Basic-Token, Cookie-Geheimnis und den Testwerten der geheimen Header – 0 Treffer.
5. **Beschreibungen in `q_columns`** für `q_urls.crawled` („1 = die URL wurde abgerufen …“) und `q_columns.type`
   („INTEGER, REAL oder TEXT“) sind wegen der Golden-Regel unverändert und jetzt ungenau; die Klarstellung steht im Handbuch.
6. **Python-zstd auf dem Build-Rechner:** dort gibt es nur Python 3.9/3.10 ohne zstd; der CLI-Test prüft dort Frame-Köpfe
   und Sichten, die Dekompression mit Python läuft in der CI (3.14, `OPENSPIDER_REQUIRE_ZSTD`) und wurde lokal mit 3.14
   geprüft. Ob das 3.14 von `setup-python` unter Linux `compression.zstd` enthält, zeigt erst der CI-Lauf; ohne zstd
   scheitert der Schritt deutlich.
7. `os-loadtest` schreibt `page_html` weiter roh (`compression` `NULL` → in der Sicht `none`, `body_bytes` `NULL`).
8. Linker-Hinweis beim Bau von `openspider` (`__eh_frame section too large`) kommt nicht aus diesem Paket.

## Messung (`crawl-site-100`, größte statische Fixture: 116 URLs, 100 HTML-Seiten; Binary dieses Stands, nach `VACUUM`)

| Crawl | Dateigröße |
|---|---|
| ohne „HTML speichern“ / „HTTP-Header“ | 720 896 Byte |
| mit beiden Schaltern | 790 528 Byte (+69 632) |

Gespeichert: 100 Quelltexte, 18 012 Byte unkomprimiert → 12 639 Byte zstd (Frames mit Inhaltsgröße), 580 Antwort-Header.

## Offene Punkte

- Entscheidung zu Abweichung 1 (Export „Redirect URL“ angleichen?) und 3 (AI-100 muss `AI_QUERY_VIEWS` nutzen).
- Auf dem Build-Rechner bleiben `$B/wt/s2-measure` (Messcrawls, von mir angelegt) und die Protokolle `$B/wt/s2-*.log`; gelöscht wird nach Abschluss nur `$B/target-s2` (Auftrag).



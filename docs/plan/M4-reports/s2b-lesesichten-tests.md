# S2b – Unabhängige Abnahmetests: Lesesichten für robots.txt und Sitemap-Dateien (OUT-277)

Zweig `paket/s2b-tests` ab `2ba5c556`. Grundlage nur die Spec (OUT-277, OUT-233, OUT-234, OUT-276, CRAWL-058 bis 060,
CRAWL-098 bis 102, TECH-210). Tests, Fixtures und Berichte des Bauers wurden nicht gelesen. Der Produktcode wurde für die
Schnittstellen gelesen, `0010_site_file_views.sql` erst nach dem Schreiben der Tests, um Befunde einzuordnen.

- Tests: `crates/os-cli/tests/acceptance_s2b_site_files.rs` (39 Tests nach dem Nachtrag, `// acceptance: independent`)
- Fixture: `tests/fixtures/acc-s2b-site-files/`; für den laufenden Crawl erzeugt der Test sein Szenario selbst
- Aufbau: echte Crawls mit dem CLI-Binary gegen `os-testsite`, gelesen mit Standard-SQLite (`mode=ro`) und Python
  `sqlite3`. Nur der Test zu Anmeldedaten crawlt über `os_engine::testing`, weil er einen eigenen Schlüsselspeicher braucht.

## Kriterium → Test → Ergebnis

Prüflauf `paket-linux` 51112638472 auf `pkg/s2b-tests` (Commit `95324a46`): 33 Tests grün, 1 rot. Der rote Test ist der
einzige Fehler im Lauf (Teil „cli, mcp, export, sched, loadtest“: 1322 grün, 1 rot); die übrigen acht Teile sind grün.
Im ersten Lauf (51096658214) waren zwei weitere Tests rot, beide wegen Fehlern im Testaufbau (relative Sitemap-Angabe,
fehlender `config_sha256` in der Archivdatei); keine Erwartung wurde dafür gelockert.

| Kriterium | Test | Ergebnis |
|---|---|---|
| 200, 404, 503, nicht erreichbar (dazu 403, 429, leer, > 500 KiB, Weiterleitung): je Origin eine Zeile mit `fetch_status`, `status_code`, `attempts` | `each_checked_origin_has_one_robots_row_with_its_status_and_code` | grün |
| Anderer Port = eigener Origin, keine doppelten Zeilen | `another_port_is_an_origin_of_its_own_and_origins_are_unique` | grün |
| `body` = ausgelieferter Text, höchstens 500 KiB | `robots_body_is_the_delivered_text_capped_at_500_kib` | grün |
| `fetched_at` ISO 8601 mit Offset, im Zeitraum des Crawls | `robots_fetched_at_is_iso_8601_with_offset_within_the_crawl` | grün |
| Eigene robots.txt: `custom`, Text aus der Konfiguration, kein Abruf, `status_code` `NULL`, kein Zeitpunkt vor dem Crawl | drei Tests `a_custom_robots_file_…` | grün |
| Modus „Ignorieren“ und „Ignorieren, aber melden“ | `in_mode_ignore_no_robots_row_claims_a_fetch`, `in_mode_ignore_but_report_the_file_is_fetched_and_listed` | grün |
| Index mit zwei Kindern, eines 404 → drei Zeilen, `parent_sitemap_id` | `an_index_and_its_two_children_are_three_rows_linked_by_parent` | grün |
| Weiterleitung: eine Zeile, `final_url`; mehrere Schritte und Hosts; ohne Weiterleitung gleich `sitemap_url` | `a_redirected_sitemap_is_one_row_…`, `final_url_is_the_end_of_a_chain_…`, `final_url_equals_sitemap_url_…` | grün |
| gzip (Datei und Content-Encoding), entpackte Größe | `gzip_sitemaps_are_read_and_size_bytes_is_the_unpacked_size` | grün |
| Ungültige Datei: `error`, gelesene Einträge bleiben; ungültige Einträge gezählt | `an_invalid_file_names_its_error_…`, `invalid_entries_are_counted_but_not_listed` | grün |
| Sitemap auf nicht erreichbarem Host | `a_sitemap_on_an_unreachable_host_has_a_row_without_a_real_status_code` | grün |
| Sitemap aus robots.txt, Konfiguration, als Start und als Listenquelle | `found_via_tells_…`, `a_sitemap_as_list_source_fills_both_views` | grün |
| `loc_raw`, `changefreq`, `priority` wie in der Datei | `entries_name_loc_raw_changefreq_and_priority_as_in_the_file`, `unusual_changefreq_and_priority_values_…` | grün |
| `sitemap_id` verweist auf `q_sitemaps` | `sitemap_id_joins_every_entry_with_its_file` | grün |
| Spalten in Reihenfolge der Spec, `q_columns` ohne Lücke, Werte im genannten Typ | `the_views_have_the_columns_of_the_spec_…`, `stored_values_have_the_type_named_in_q_columns` | grün |
| Bisherige Spalten von `q_sitemap_urls` und alle Zeilen von `q_columns` aus Schema 9 unverändert | `the_old_columns_of_q_sitemap_urls_and_their_descriptions_are_unchanged` | grün |
| Migriert aus Schema 5 bis 9: dieselben Zeilen, `final_url` `NULL` | zwei Tests `files_migrated_from_schema_5_to_9_…` | grün |
| Lesen im laufenden Crawl, nach Pause und Fortsetzen dieselben Zeilen | `the_views_are_readable_while_running_and_stay_the_same_over_pause_and_resume` | grün |
| Python `sqlite3` ohne OpenSpider-Code; Beispielleser, auch mit nicht migrierter Datei | `plain_python_sqlite3_…`, `the_example_reader_…` | grün |
| Kein Kennwort, Basic-Token oder Cookie in einer `q_`-Sicht | `credentials_and_cookies_of_the_crawl_never_appear_in_any_view` | grün |
| KI-Positivliste ohne `q_robots_files`; `sql_query` liest beide Sichten | `the_ai_query_does_not_offer_the_robots_view`, `the_mcp_tool_sql_query_sees_both_views` | grün |

## Nachtrag 22.12.2026

Der Orchestrator hat Befund 1 und die Lücken in OUT-277 entschieden (Nachtrag 22.12.2026). `int/1222` ist hereingeholt, die
Tests sind angeglichen:

| Festlegung | Test |
|---|---|
| `changefreq` klein, ohne Leerraum, auch bei unbekannten Werten; fehlend `NULL` | `changefreq_is_lowercase_trimmed_and_null_when_missing` (ersetzt den roten Test) |
| `priority`: nicht lesbar = `NULL`, Bereich ungeprüft | `unusual_changefreq_and_priority_values_…` (verschärft) |
| `loc_raw`: Zeichenverweise aufgelöst, ohne Leerraum am Rand, sonst unverändert | `loc_raw_is_the_xml_text_without_outer_whitespace_and_otherwise_unchanged` (neu) |
| Modus „Ignorieren“: keine Zeile | `in_mode_ignore_there_is_no_robots_row` (verschärft) |
| `q_sitemaps.status_code` ohne Antwort `NULL` | `a_sitemap_on_an_unreachable_host_has_a_row_without_a_status_code` (verschärft) |
| `entries` mit ungültigen Einträgen | `invalid_entries_are_counted_but_not_listed` (verschärft) |
| `found_via`-Werte, Kinder erben | `found_via_tells_…`, `a_sitemap_as_list_source_fills_both_views` (verschärft) |
| Mehr als fünf Weiterleitungen | `more_than_five_redirects_stop_at_the_last_requested_address`, `five_redirects_are_followed_to_the_sitemap`, `robots_txt_with_more_than_five_redirects_counts_as_not_found` (neu) |
| Doppelte Adresse in einer Datei | `a_repeated_address_is_one_row_per_file_and_entries_counts_every_entry` (neu) |

Offen bleibt `kind`: Der Nachtrag nennt die Werte nicht. Umgesetzt sind `urlset`, `index`, `invalid`; TECH-210 sagt
`sitemapindex`. Der Nachtrag steht außerdem hinter der Überschrift „## 14“ statt im Eintrag OUT-277.

Ergebnis: Lauf 51159775677 auf `pkg/s2b-tests` (Commit `c66b60a1`): **39 von 39 grün**, Teil „cli, mcp, export, sched,
loadtest“ 1345 grün, 0 rot. „fmt + clippy“ und „ai, integrations, testsite“ scheiterten in diesem Lauf an einem Fehler aus
`int/1222` (`acceptance_ev02_client.rs`: fehlendes Feld `website_id`), dort behoben mit `510848b1`.

## Befund (Stand vor dem Nachtrag)

1. **`changefreq` wird kleingeschrieben.** Aus `<changefreq>Weekly</changefreq>` wird `weekly`. OUT-277 verlangt den Wert
   „wie in der Datei“. Ursache: `os-parse/src/sitemap.rs` schreibt den Wert schon beim Lesen klein; `q_columns`
   beschreibt die Spalte mit „in Kleinbuchstaben“. Dieselbe Spec sagt, die Werte stammten aus dem ohnehin Gespeicherten,
   und das ist kleingeschrieben. Zu entscheiden ist also: Parser ändern oder den Satz in OUT-277 anpassen.

## Lücken der Spec (Stand vor dem Nachtrag)

1. `priority`: Typ nicht festgelegt. Umgesetzt ist `REAL`; Werte, die keine Zahl sind (`hoch`, `0,5`, `NaN`), werden
   `NULL`, `0.80` und `0.8` sind nicht unterscheidbar. „Wie in der Datei“ passt darauf nicht. Die Tests lassen `NULL` oder
   den Text zu.
2. `ignored`: Der Wert ist genannt, der Code schreibt ihn aber nirgends; im Modus „Ignorieren“ gibt es keine Zeile. Das
   passt zu „dessen robots.txt der Crawl geprüft hat“, macht den Wert aber bedeutungslos.
3. `kind` und `found_via`: Werte nicht aufgezählt. Umgesetzt ist `index`, TECH-210 nennt den Typ `sitemapindex`.
4. `loc_raw`: offen, ob `&amp;` und Leerraum am Rand erhalten bleiben. Der Test lässt beides zu.
5. `q_sitemaps.status_code` ohne HTTP-Antwort: `NULL` ist nur für `q_robots_files` festgelegt. Der Test lässt auch `0` zu.
6. `entries`: offen, ob ungültige Einträge mitzählen (laut `q_columns` ja).
7. Mehr als 5 Weiterleitungen: weder `final_url` noch `fetch_status` sind festgelegt.
8. Dieselbe URL zweimal in einer Datei: OUT-234 verlangt eine Zeile je Eintrag, die Tabelle hält je Datei und URL nur eine
   (Schlüssel `sitemap_id`, `url_id`, schon vor diesem Paket).

## Nicht geprüft

- Golden aus OUT-234: gehört dem Bauer. Ersatz ist der Vergleich mit der Sicht aus Schema 9.
- Migration echter Dateien der Versionen 1.0 bis 1.1: Das Archiv enthält keine mit Sitemaps. Die alten Dateien entstehen
  aus der Archivdatei des Schemas und den Zeilen eines neuen Crawls.
- Fortsetzen eines Crawls, den eine ältere Version pausiert hat.
- KI-Abfrage mit Anbieter-Mock: geprüft ist nur die Positivliste.
- BOM und ungültiges UTF-8 in robots.txt, HTTPS-Origins, 50-MB-Sitemaps; macOS und Windows (der Prüflauf ist Linux).

## Nebenbei aufgefallen (nicht OUT-277)

- CRAWL-148 (relative Angaben in `sitemaps.urls`) ist nicht umgesetzt: `/werte.xml` wird verworfen. Der Eintrag gehört zu
  „1.x (nach 1.0)“.
- Der Beispielleser bricht bei Dateien ohne `config_sha256` ab (künstliche Archivdateien, `NULL` nach OUT-233 erlaubt).

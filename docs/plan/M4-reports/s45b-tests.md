# S4b Fallenwächter und S5b Ressourcengrenzen – unabhängige Abnahmetests (CRAWL-153, CRAWL-157)

Testagent ohne Kontext der Bauer, 23.12.2026. Erwartungswerte nur aus `docs/spec/01-crawl.md`: CRAWL-153 und CRAWL-157
samt Nachträgen vom 22. und 23.12.2026, dazu CRAWL-152, CRAWL-154, CRAWL-156 und die „Klärungen vor dem Bau von S4 und
S5“. Nicht gelesen: die Tests und Berichte der Bauer sowie die Fixtures `crawl-trap` und `crawl-limits`. Gelesen wurden
Konfiguration, Migration 0011, Testhelfer, das Handbuch (Schlüssel in `detail`) und die ersten 60 Zeilen von
`resource_limits.rs`; bei Suchläufen wurden einzelne Log-Zeilen aus `trap_guard.rs` sichtbar. Punkt 14 in CRAWL-152
(robots.txt und Plätze) gehört nicht zum Auftrag.

Testdateien (85 Tests):

- `crates/os-engine/tests/acceptance_s4b_echte_seiten.rs` (10): nachgebaute Websites mit und ohne Wächter
- `crates/os-engine/tests/acceptance_s4b_fallen.rs` (35): Fallen, Schwellen, Belege, Fundwege, Zusammenspiel
- `crates/os-engine/tests/acceptance_s4b_pause.rs` (9): Pausieren, geänderte Schwellen, Threads, „Neu crawlen“
- `crates/os-engine/tests/acceptance_s5b_ressourcen.rs` (20)
- `crates/os-cli/tests/acceptance_s45b_cli.rs` (11): Binary gegen die Testsite, Absturz, echter Browser
- `crates/os-engine/tests/acceptance_s45b_support/mod.rs`: Hilfen (Websites als Funktion im Speicher, auch endlos)

Keine Wanduhr-Budgets, nur Wartepunkte.

## Ergebnis je Prüfpunkt

| Prüfpunkt | Tests | Ergebnis |
|---|---|---|
| Echte Seiten: Shop mit 11 Filtern, 100 Blätterseiten und 300 Produkten; Shop hinter `/index.php` mit 15 Kombinationen; Blog mit Datumsarchiven; Forum; 5 Märkte mit unübersetzten Seiten; Dokumentation mit zehn Segmenten – gleiche Anfragen, Zeilen und Links, 1 und 8 Threads | `a_shop_…` (2), `a_blog_…`, `a_forum_…`, `a_multilingual_…`, `documentation_with_deep_paths_…` | grün |
| Echte Seiten: App mit 60 Produkten, fünf Arten leerer Gerüste (auch `noscript` mit 15 Wörtern, Menü und Fußzeile), mit und ohne Rendering | `an_app_that_loads_…`, `requires_chromium_an_app_…` | grün |
| Verlust, den die Spec in Kauf nimmt, steht vollständig in Beleg und Manifest | `documentation_below_ten_segments_…`, `a_system_behind_one_script_…`, `twenty_identical_placeholders_…` | grün |
| `repeat`: endlose Ketten auf zwei Hosts, Blocklängen, Muster, Ziffern, Schreibweise; `evidence_pages` 0, 1, 9, 10, 11 | `endless_repeating_…`, `repeat_finds_…`, `the_number_of_evidence_pages_…` | grün |
| `depth`: endlose Kette, Rand, Anfang je Muster, größte gemessene Tiefe | `a_path_growing_…`, `depth_starts_above_…` | grün |
| `params`: 57 Kombinationen, 29 gegen 30, 79 gegen 80 Adressen, Namen der Blätterung, Pfadstamm; Produkte bleiben erhalten | `all_combinations_…`, `the_parameter_threshold_…`, `sets_ignore_…`, `the_path_stem_…`, `a_filter_trap_…` | grün |
| `content`: 19 gegen 20 Seiten, 75 gegen 80 %, Anteil 1, 50 und 100 %, mehr als 128 Hashes, 9 gegen 10 Wörter, Fehlerseiten, leere und andere Antworten, Rendering, ohne Hash | acht Tests ab `the_same_page_…` | grün |
| `level`: Zahlen des Kriteriums, alle drei Schwellen am Rand, Erneuerung bei jedem Ende | `a_level_growing_…`, `level_thresholds_…`, `level_is_renewed_…` | grün |
| Alle Fallen zugleich mit Deckel 50, darunter Kalender, Sitzungskennungen und wachsender Baum: Ende von selbst, 20 gewöhnliche Seiten vollständig | `guard_and_cap_together_…` | grün |
| Fundwege: neun gebremste, fünf ausgenommene, je für alle vier Signale; Start, Liste, Sitemap; externe URLs | `every_signal_brakes_…`, `redirect_targets_and_resources_…`, `start_and_list_…`, `sitemap_urls_…`, `external_urls_…` | grün |
| Reihenfolge der Signale und Prüfungen, Plätze von Wächter und Deckel getrennt, neuer Grund gilt, einmal zählen | `a_url_with_several_…`, `earlier_checks_…`, `guard_and_cap_do_not_…`, `the_newest_reason_…`, `a_url_rejected_…` | grün |
| Pause an fünf Stellen und sieben Pausen hintereinander: gleiche Seiten, gleiche Belege; 10 Threads; Strg+C; harter Abbruch | `pausing_anywhere_…`, `many_pauses_…`, `many_threads_…`, `ctrl_c_…`, `a_crash_after_the_lock_…` | grün |
| Schwellen in der Pause geändert, Wächter aus- und eingeschaltet | `thresholds_changed_…` | grün |
| `content_min_pages` in der Pause gesenkt | `a_lower_content_minimum_…` | **rot (Befund 1)** |
| Wächter aus: Request-Log und Zeilen unverändert | `switched_off_…`, `default_values_…` | grün |
| Werte außerhalb der Bereiche → Exit 2; Hinweise im Log; eine `warn`-Zeile je Beleg | `values_out_of_range_…`, `the_guard_alone_…`, `without_the_hash_…`, `traps_are_braked_…` | grün |
| Ressourcen: jede Grenze am Wert, eins darüber und darunter, 1 und 10 Threads, 50 Seiten unberührt | `each_limit_is_exact_…`, `a_hundred_of_five_hundred_…` | grün |
| 17 Arten der Einbindung, auch `object`, `embed`, `preload`, Schriften; Rahmen zählen nicht | `every_way_of_embedding_…`, `files_named_in_a_stylesheet_…`, `frames_…` | grün |
| Typ über Weiterleitungen (vier Typen, Grenze 1 bis 4) und über eine Pause | `redirects_keep_the_type_…`, `the_type_of_a_redirect_…` | grün |
| Dieselbe Datei als Bild und Link, in jeder Reihenfolge; Bildergalerie | `a_skipped_image_…`, `the_first_way_…`, `an_image_wrapped_…` | grün |
| Externes Budget, Weiterleitungen zwischen den Hosts, außerhalb des Startordners, Wächter und Deckel | vier Tests | grün |
| Pausen, erhöhte Grenze, „Neu crawlen“, harter Abbruch | `pauses_do_not_reset_…`, `a_limit_raised_…`, `recrawling_fetches_…`, `a_crash_does_not_…` | grün |
| Statustext in beiden Sprachen, Zeilen ohne Statuscode, Rendering mit einem Skript | `skipped_resources_…`, `with_rendering_the_limit_…` | grün |

## Lauf

GitHub-Lauf 51224940357 (`pkg/s45b-tests`, Linux): die 74 Tests der Engine grün bis auf Befund 1, die 11 Tests der
Kommandozeile grün bis auf `requires_chromium_an_app_…`. Der war dort ein Testfehler: Eine Hilfe entfernte
`OPENSPIDER_CHROMIUM`, sodass ein Browser ohne nutzbare Sandbox startete. Er ist berichtigt und unter macOS grün, unter Linux danach nicht
erneut gelaufen.
Außerhalb dieses Pakets rot: `custom-endpoint.test.tsx` (13 statt 12 Einträge), aus `int/1222`.

## Befunde gegen die Spec

1. **`content_min_pages` in der Pause gesenkt wirkt zu spät** (`a_lower_content_minimum_applies_from_the_resume_on`, rot;
   klein). Vor der Pause sind sechs gleiche Seiten eines Musters abgerufen, in der Pause sinkt die Mindestzahl von 20 auf 6.
   Die sechs danach gefundenen Adressen werden alle aufgenommen; der Beleg entsteht erst mit der siebten Seite
   (`pages` = 7, `admitted` = 12, `rejected` = 0). Nach „Änderungen in der Pause“ (Grundsätze des Nachtrags vom 14.12.)
   gelten Schwellen ab dem Fortsetzen für neu gefundene URLs, und die Bedingung aus der Tabelle in CRAWL-153 ist beim
   Fortsetzen schon erfüllt. Der Fehler lässt zu viel durch und kostet keine Seite.

## Lücken der Spec

1. **Wächter erst in der Pause eingeschaltet:** Zählen Inhalte der Seiten, die vorher ohne Wächter abgerufen wurden, für
   `content`? Das Produkt zählt sie nicht; `repeat` zählt frühere URLs mit.
2. **`admitted`:** Bei `repeat`, `depth` und `params` zählt das Produkt nur URLs, die das Signal tragen. Das steht im
   Handbuch, nicht in der Tabelle der Spalten.
3. **„Sichtbarer Text im Quelltext“:** Unklar, ob `noscript`, Menü und Fußzeile dazugehören. Geprüft und erfüllt ist nur,
   dass Gerüste mit solchen Teilen keine Seiten verlieren.
4. **Muster von `depth`:** Ein abschließender Schrägstrich ist nur für `repeat` festgelegt; die Tests lassen beides zu.
5. **Statustext für übersprungene Ressourcen** ist nicht festgelegt (Produkt: „Not Crawled (Resource Limit)“). Auch ob
   solche Zeilen in Tabs außer „Intern“ stehen, ist offen.
6. **Ressourcen und robots.txt:** Offen ist, ob eine gesperrte Ressource einen Platz der Grenze belegt.

## Nicht geprüft

- robots.txt und Plätze (CRAWL-152, Punkt 14), wird noch gebaut.
- Goldens der Fixtures `crawl-trap` und `crawl-limits`; statt ihrer eigene Websites mit vorgerechneten Zahlen.
- Vergleich des Request-Logs mit einer Version vor S4b und S5b; verglichen sind nicht gesetzte, neutrale und nie
  erreichte Werte.
- Positivliste der KI-Abfrage und `sql_query` (Klärung 14), HSTS-Umleitungen und URLs aus API-Quellen im Wächter,
  Auslagern der Warteschlange, Speicherbedarf und Tempo bei sehr vielen Mustern.
- Echte Websites: Alle Vergleiche laufen gegen nachgebaute.

## Eignung als Vorgabe für Server-Crawls

Technisch ja: Auf keiner der nachgebauten gewöhnlichen Websites ging eine Seite verloren, jede Falle wurde gebremst, und
Zähler, Belege und `restricted` stimmten in jedem Lauf überein. Als Vorgabe nur zusammen mit dem Musterdeckel, weil der
Wächter allein Kalender und andere Zählfallen nicht bremst.

Drei Fälle kosten nach der Spec echte Seiten. Der Betreiber sollte sie an `restricted` und `q_trap_evidence` erkennen und
melden, nicht verschweigen:

- **Alles hinter einem Skript und mindestens 30 Kombinationen:** Danach kommen nur noch 50 Adressen durch. Im Test gingen
  251 von 300 Produkten verloren. Das ist der größte Verlust; für Server-Crawls empfehle ich, `param_extra_urls` deutlich
  zu erhöhen oder `params` zunächst nur zu beobachten.
- **Viele gleiche Platzhalterseiten zuerst:** 20 gleiche Seiten am Anfang sperren das ganze Muster. Im Test gingen 80 echte
  Stellenanzeigen verloren.
- **Pfade mit mehr als zehn Segmenten:** Je Anfang bleiben drei Seiten, im Test drei von zwölf. Für Dokumentationen hilft ein höheres
  `max_path_segments`.

Vor dem Umschalten auf „an“ gehört ein Vergleich mit und ohne Wächter auf echten Websites.

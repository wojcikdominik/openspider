# S4a Musterdeckel – unabhängige Abnahmetests (CRAWL-152 bis CRAWL-154)

Testagent ohne Kontext des Bauers. Erwartungswerte nur aus `docs/spec/01-crawl.md`: CRAWL-152 samt Nachtrag vom
22.12.2026, Beleg `cap` und Sicht aus CRAWL-153, Zähler aus CRAWL-154, „Klärungen vor dem Bau von S4 und S5“, soweit sie
den Deckel betreffen. Nicht gelesen: `musterdeckel.rs`, `fundament_s45.rs`, `trap_evidence.rs`, die Fixture `crawl-trap`,
`pattern_guard.rs` und der Bericht des Bauers. Bei zwei Suchläufen wurden eine Zeile aus `musterdeckel.rs`
(Sitemap-Einstellung) und wenige Zeilen aus `frontier.rs` (Umgang mit Fragmenten) sichtbar.

Testdateien:

- `crates/os-engine/tests/acceptance_s4a_pattern_cap.rs` (Website im Speicher; HSTS gegen die Testsite über TLS)
- `crates/os-engine/tests/acceptance_s4a_untracked.rs` (eigenes Programm, weil die Diagnosezahl prozessweit gilt)
- `crates/os-cli/tests/acceptance_s4a_pattern_cap_cli.rs` (Binary `openspider` gegen `os-testsite`)

Der Musterschlüssel wird von außen geprüft: Mit Deckel 1 hat jedes verfolgte Muster ab der zweiten URL einen Beleg, und
dessen Spalte `pattern` ist der Schlüssel. Keine Wanduhr-Budgets, nur Wartepunkte.

## Ergebnis je Prüfpunkt

| Prüfpunkt | Tests | Ergebnis |
|---|---|---|
| Schlüssel: Zahlen, Daten, UUIDs, Hashwerte, Länge 19/20, nur Bindestriche | `numbers_dates_and_identifiers_become_placeholders` | grün |
| Schlüssel: Schreibweise, Umlaute, Prozentkodierung | `letter_case_and_percent_encoding_stay_in_the_key` | grün |
| Schlüssel: Parameter (Reihenfolge, doppelt, leer, ohne Wert, kodiert) | `parameter_names_are_sorted_distinct_and_without_values`, `empty_pairs_and_an_empty_query_add_no_parameter_name` | grün |
| Schlüssel: Host, Port, Schema, IDN, leeres Segment | `host_and_port_belong_to_the_key_and_the_scheme_does_not`, `an_empty_segment_inside_the_path_is_kept` | grün |
| `pattern_id_min_length` 8, 16, 64 | `the_minimum_length_of_identifiers_is_configurable_at_both_ends` | grün |
| Vorrangregeln: Familie, Reihenfolge, Vollübereinstimmung, kodierte URL, zwei Hosts, leeres `detail` | `a_priority_rule_…`, `the_first_matching_rule_…`, `rules_match_…`, `one_rule_covering_two_hosts_…` | grün |
| Deckel genau am Grenzwert (n = 4, 5, 6 bei 5), 10 Threads | `the_cap_bites_exactly_after_the_limit`, `many_threads_never_admit_more_than_the_cap` | grün |
| Beleg: erste fünf Beispiele, `counter_name`, `numeric_pair`, `q_columns` | `the_evidence_names_…`, `the_detail_marks_…`, `the_view_is_described_…` | grün |
| Manifest = Summe `rejected` = Zeilen der Datei; einmal zählen | `assert_consistent` in fast allen Tests, `a_rejected_url_linked_from_many_pages_counts_once` | grün |
| Frühere Prüfungen belegen keinen Platz; neuer Grund gilt (Klärung 7) | `urls_failing_an_earlier_check_…`, `the_crawl_depth_…`, `nofollow_takes_no_slot_…` | grün |
| Start, Liste, Sitemap (`<loc>` gegen hreflang) | `the_start_url_…`, `list_urls_…`, `sitemap_urls_…`, `exempt_sitemap_urls_…`, `hreflang_targets_…` | grün |
| 3xx gegen Meta-Refresh, HTTP-Refresh, JavaScript; HSTS | `http_redirect_targets_…`, `a_rejected_url_reached_by_redirect_…`, `meta_and_http_refresh_…`, `a_chain_of_javascript_redirects_…`, `hsts_upgrades_…` | grün |
| Canonical (HTML, Header, immer folgen), hreflang, next/prev, iframe, Mobile Alternate | `every_other_link_type_is_capped` | grün |
| Ressourcen und ihre Weiterleitungsziele | `resources_and_their_redirect_targets_…` | grün |
| Externe URLs, außerhalb des Startordners, mehrere Hosts, Fragmente | `external_urls_and_…`, `hosts_have_separate_caps`, `a_url_with_a_fragment_takes_one_slot` | grün |
| Rendering: rohe und gerenderte Links | `links_from_raw_and_rendered_html_share_the_cap` | grün |
| Deckel aus: Request-Log und Zeilen (`q_urls`, `q_links`, `q_sitemap_urls`) gleich | `switched_off_nothing_changes`, `a_cap_of_zero_leaves_the_request_log_as_it_was` | grün |
| Pausieren und Fortsetzen: mehrfach, viele Threads, wartende URLs, alle Fundwege | `repeated_pauses_…`, `a_pause_with_many_threads_…`, `waiting_urls_…`, `resuming_restores_…`, `a_rejection_from_before_…` | grün |
| Deckel in der Pause erhöht, aus- und eingeschaltet | `a_cap_raised_…`, `a_cap_switched_off_…`, `a_cap_switched_on_…` | grün |
| Von Hand hinzugefügt (pausiert, laufend), neu gecrawlt | `urls_added_by_hand_…` (2), `recrawling_ignores_the_cap_…` | grün |
| Dateien mit Schema 1–10 und alle Release-Dateien; pausierte Dateien mit Schema 1 und 2 | `files_of_every_older_schema_…`, `paused_files_of_the_first_schemas_…` | grün |
| 300 statische Seiten: kein Zählerstand | `static_pages_are_neither_counted_nor_capped` | grün |
| CLI: 50 von 500 (1 und 10 Threads), `warn`-Zeile, kein Ereignis in der Datei | `fifty_of_five_hundred_pages_…` | grün |
| CLI: Liste 200, Sitemap 200/50 | `a_list_of_two_hundred_…`, `two_hundred_sitemap_urls_…` | grün |
| CLI: ungültige Werte → Exit 2 ohne Anfrage und Datei | `values_out_of_range_…` | grün |
| CLI: Strg+C, Fortsetzen mit 50 und 80; harter Abbruch vor und nach der ersten Abweisung | `ctrl_c_and_resume_…`, `a_crash_neither_…`, `a_crash_after_…` | grün |

## Befunde gegen die Spec

Keine.

Im ersten Lauf war `a_url_with_a_fragment_takes_one_slot` rot. Ursache war der Test: Seine allgemeine Prüfung zählte die
Zeilen der Datei, erwartete aber zugleich `rejected = 1`. Mit „Fragment-Bezeichner crawlen“ steht eine abgewiesene
Adresse `/l/4#a` zweimal mit dem Grund `pattern_cap` in der Datei (mit und ohne Fragment), Beleg und Manifest zählen sie
einmal. Der Test vergleicht jetzt die Adresse ohne Fragment. Siehe Lücke 1.

## Lücken der Spec

1. **Fragmente:** Klärung 9 sagt nicht, ob `/a#x`, `/a#y` und `/a` zusammen einen Platz oder je einen belegen. CRAWL-154
   („verschiedene interne URLs“) sagt nicht, ob eine Adresse mit und ohne Fragment einmal oder zweimal zählt.
2. **robots.txt:** Die Reihenfolge der Prüfungen nennt sie nicht. Offen ist, ob eine per robots.txt gesperrte URL einen
   Platz im Deckel belegt.
3. **Deckel in der Pause gesenkt:** Offen ist, ob schon wartende URLs über dem neuen Deckel noch abgerufen werden.
4. **Vorrangregeln, `pattern_id_min_length` oder Ausnahme für Sitemaps in der Pause geändert:** Offen ist, ob der
   Zählerstand nach den neuen Regeln neu gebildet wird. Der Test mit den Dateien aus Schema 1 und 2 setzt das für neue
   Vorrangregeln voraus und ist grün.
5. **`scope.regex_partial_match`:** „wie Include/Exclude“ und „Vollübereinstimmung“ widersprechen sich, wenn der Schalter
   an ist.
6. **Parameter ohne Namen** (`?=5`), Sortierung bei gemischter Schreibweise und mehrere Schrägstriche am Pfadende
   (`/a/1//`) sind nicht festgelegt. Leere Paare (`&&`) sind nur in CRAWL-070 geregelt; der Test überträgt das.
7. **Zuerst Ressource, dann Link:** Offen ist, ob eine URL einen Platz belegt, die zuerst als Bild und später als Link
   gefunden wird.
8. **Mehrere Zählparameter** in einem Muster: Offen ist, welcher als `counter_name` erscheint.

## Nicht geprüft

- Die Punkte aus den Lücken, soweit oben nichts anderes steht.
- Weiterleitung per JavaScript mit echtem Browser; geprüft ist sie mit einem Ersatz für den Browser.
- Session-Schutz als frühere Prüfung (braucht eine Formular-Anmeldung), URLs aus API-Quellen (Klärung 8), AMP.
- Speicherbedarf und Tempo bei sehr vielen Mustern; Auslagern der Warteschlange.
- Fallenwächter (`trap_guard`) und Grenzen für externe Ziele: noch nicht gebaut.

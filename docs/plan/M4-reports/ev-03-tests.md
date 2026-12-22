# Unabhängige Abnahme EV-01 und EV-03 (Kopie und Sendeablauf für evnxt)

Stand 22.12.2026. Grundlage: `docs/spec/12-evnxt.md`, CLOUD-010 bis CLOUD-014, CLOUD-017, CLOUD-018 und Abschnitt F. Tests und Berichte des Bauers wurden nicht gelesen. Der Produktcode wurde für Aufrufe gelesen, dabei auch Teile der Umsetzung (`share/clean.rs`, `evnxt/flow.rs`, `evnxt/transfer.rs`); erwartetes Verhalten stammt nur aus der Spec.

Ergebnis auf dem Mac mini (Dev-Profil): 97 von 99 Tests grün auf `int/1222` (`d4f65d5b`). Rot sind die zwei Tests zu eigenen Request-Headern; zusammen mit `fix/ev-eigene-header` sind alle 99 grün. Clippy für diese Testprogramme: sauber.

| Testprogramm | Tests | Inhalt |
|---|---|---|
| `crates/os-store/tests/acceptance_ev01_copy.rs` | 21 | Inhalt der Kopie |
| `crates/os-store/tests/acceptance_ev01_proof.rs` | 18 | Nachweis, Inhaltskennung, Erkennung |
| `crates/os-integrations/tests/acceptance_ev03_flow.rs` | 37 | Ablauf gegen einen eigenen Testserver |
| `crates/os-integrations/tests/acceptance_ev03_privacy.rs` | 17 | Schlüssel, Geheimnisse, Bestätigungen, Stand, Zuordnung |
| `crates/os-integrations/tests/acceptance_ev03_answers.rs` | 6 | Ablauf mit den echten Antworten des Dienstes |

## Kriterium → Test

| Kriterium | Test | Ergebnis |
|---|---|---|
| CLOUD-011 jede Tabelle auf der Positivliste oder leer, künftige Tabelle leer | `every_table_outside_the_list_is_empty`, `a_future_table_is_empty` | grün |
| CLOUD-011 jede Textspalte eingestuft, Markierungen in allen Spalten und in den rohen Bytes | `every_column_of_the_shared_tables_is_classified`, `only_listed_markers_reach_the_copy` | grün |
| CLOUD-011 fremde Hosts: robots.txt, Header, Quelltext, Inhaltsfelder, Links, Canonicals, `Content-Length` | `nothing_but_address_and_result_of_foreign_hosts`, `links_and_canonicals_found_on_foreign_pages_stay_home`, `only_a_numeric_content_length_of_foreign_hosts_is_kept`, `robots_files_need_scheme_and_port_of_an_internal_url`, `internal_hosts_keep_their_content` | grün |
| CLOUD-011 Konfiguration, Metadaten, Header-Liste, Lesesichten | `the_configuration_is_reduced_to_the_listed_sections`, `metadata_keeps_only_what_the_manifest_reads`, `only_listed_response_headers_are_kept`, `views_match_the_original_except_where_the_spec_says_so` | grün |
| CLOUD-011 Original byte-gleich, WAL, ältere Schemata, ein zstd-Frame, Beispielleser | `the_original_is_never_touched`, `uncheckpointed_content_is_copied_without_touching_the_original`, `older_files_are_copied_in_the_current_schema`, `the_package_is_one_verified_frame`, `the_example_reader_accepts_the_copy` | grün |
| CLOUD-011 Zugangsdaten in Adressen | `credentials_in_addresses_are_refused_with_table_and_count`, `every_spelling_of_userinfo_is_found`, `an_at_sign_elsewhere_does_not_block`, `credentials_in_an_address_stop_the_upload` | grün |
| CLOUD-011 bekannte Geheimnisse in drei Schreibweisen, Mindestlänge, Blockgrenzen | `a_known_secret_is_found_in_every_column_and_spelling`, `a_known_secret_is_found_in_the_page_source`, `a_secret_across_block_boundaries_is_found`, `the_minimum_length_is_eight` | grün |
| CLOUD-011 Cookies mit und ohne Anmeldung | `a_site_cookie_needs_confirmation_without_login_and_blocks_with_login`, `short_or_plain_cookies_are_no_finding`, `a_site_cookie_in_the_source_is_never_sent_unasked` | grün |
| CLOUD-011 eigene Request-Header | `own_headers_refuse_or_ask_depending_on_name_and_value`, `a_harmless_own_header_asks_before_sending` | rot bis `fix/ev-eigene-header` |
| CLOUD-014 Inhaltskennung | `the_content_id_ignores_what_does_not_matter`, `the_content_id_sees_every_change` | grün |
| CLOUD-018, CLOUD-010 nur fertige, sendbare Crawls | `only_completed_spider_crawls_can_be_sent`, `stored_source_and_headers_decide`, `unsendable_crawls_cause_no_request` | grün |
| CLOUD-010 passende Website, Kontingent an beiden Stellen, Größe | `only_a_matching_and_enabled_website_is_accepted`, `an_exhausted_quota_is_caught_at_both_checks`, `a_copy_over_the_limit_is_never_announced` | grün |
| CLOUD-017 Einwilligung | `without_consent_nothing_is_sent`, `withdrawing_consent_stops_a_running_transfer`, `resuming_needs_consent_too` | grün |
| CLOUD-012 jede Anfrage bzw. Antwort geht einmal verloren | `any_single_lost_message_is_survived` | grün |
| CLOUD-012 Prozessende an jeder Anfrage, Fortsetzen ohne doppelte Teile | `after_the_app_ends_anywhere_the_upload_is_resumed` | grün |
| CLOUD-012 Ausfall 30 min, Drosselung, Backoff | `a_long_outage_halts_and_continues`, `waiting_times_follow_the_service_or_the_backoff` | grün |
| CLOUD-012 Abbruch in jeder Phase, nach dem Abschluss, ohne Netz | `cancelling_in_any_phase_cleans_up_on_both_sides`, `cancelling_after_a_confirmed_completion_reports_transferred`, `a_cancellation_without_network_is_reported_later` | grün |
| CLOUD-012 verfallen, veränderte Kopie, falsche Prüfsummen, Platte voll, 24 h | `an_expired_upload_starts_over_and_counts_once`, `a_changed_local_copy_is_never_continued`, `a_damaged_part_is_resent_five_times_at_most`, `a_wrong_total_checksum_fails_and_can_be_sent_again`, `too_little_disk_space_is_reported_before_building`, `a_full_disk_during_the_build_leaves_nothing_behind`, `leftovers_are_removed_after_a_day` | grün |
| CLOUD-012 gleichzeitige Vorgänge, andere Konten | `one_crawl_is_sent_once_at_a_time`, `a_second_crawl_waits_for_the_first`, `a_revoked_key_halts_until_the_same_account_reconnects`, `discarding_with_another_account_tells_it_nothing` | grün |
| CLOUD-013, CLOUD-014 erneut senden, Verlauf je Crawl und Website | `unchanged_content_is_not_transferred_again`, `a_changed_crawl_replaces_its_previous_version`, `one_crawl_at_two_websites_has_two_histories`, `two_websites_of_one_crawl_do_not_disturb_each_other` | grün |
| CLOUD-001 Schlüssel verlässt den Host nie und steht nirgends | `redirects_never_carry_the_key_away`, `the_key_appears_nowhere_even_if_the_service_echoes_it`, `the_key_is_not_part_of_the_journal` | grün |
| CLOUD-013 Abfrageabstand, Endzustand, 401, Adressen | `a_sent_upload_is_polled_until_it_is_final`, `polling_respects_restart_revocation_and_account`, `only_addresses_of_the_service_are_opened` | grün |
| Abschnitt F echte Antworten steuern den Ablauf | `acceptance_ev03_answers.rs` (6 Tests) | grün |

## Befunde

1. **Behoben.** Seit Schema 11 fehlten sechs Manifest-Schlüssel in der Kopie (CLOUD-011, `crawl_meta`).
2. **Behoben.** Derselbe Crawl an zwei Websites ergab nur einen Eintrag im Verlauf (CLOUD-013).
3. **Offen, Entscheidung zur Spec nötig.** Zugangsdaten in den Antwort-Headern `Location` und `Link` sowie in `robots_files.body` gehen ohne Meldung mit. CLOUD-011 nennt diese Stellen nicht.
4. **Offen, Entscheidung zur Spec nötig.** Von einem eigenen `Cookie`-Header wird nur der ganze Wert gesucht. Ein einzelner Cookie-Wert daraus im Quelltext bleibt unbemerkt.

3 und 4 sind mit einer Wegwerfprobe gemessen, nicht mit einem Abnahmetest.

## Lücken der Spec

- CLOUD-014 zählt `q_robots_files` nicht zur Inhaltskennung. Das Produkt berücksichtigt robots.txt trotzdem, was sinnvoll ist. Die Aufzählung sollte nachgezogen werden.
- `q_trap_evidence` ist eine `q_`-Sicht, ihre Tabelle steht aber weder auf der Positivliste noch unter den Abweichungen der Lesesichten. In der Kopie ist sie leer.
- „Fremde Hosts“ nennt Schema und Port nur für `robots_files`, das Kriterium aber `localhost` mit anderem Port. Das Produkt behandelt den anderen Port auch bei Headern und Quelltext als fremd.
- Bei Inhaltsfeldern fremder Seiten ist offen, ob `indexability`, `indexability_status` und `meta_refresh_delay` dazugehören. Sie sind nicht geprüft.

## Nicht geprüft

- 60 s Stillstand und langsame Teile (Client, EV-02), Reaktionszeiten der Oberfläche, Benchmark mit 2 GB.
- Hartes Beenden als echter Prozess: Die Tests lassen den Vorgang fallen und öffnen neu.
- Windows. Zeitbudgets enthält dieses Paket nicht.

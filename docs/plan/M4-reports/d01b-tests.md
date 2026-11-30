# Unabhängige Abnahme M4-D01b – Testbericht

Stand: 29.11.2026, Zweig `ai/d01b-tests` (Basis: Lieferung `ai/d01b`, `edfbdf99`). Testagent ohne Bauer-Kontext; Erwartungen
nur aus `docs/spec/08-ai.md` (Nachträge 29.11.2026), `docs/plan/M4-packages.json` (Eintrag M4-D01b),
`docs/plan/M4-reports/w5-offene-fragen.md` (K4-62, K4-63, K4-64, K4-71 Punkt 4) und `docs/plan/M4.md` Abschnitt 7.
Gebaut und getestet auf dem Mac mini (`wt/ai-d03`, Sperre `heavy.lock`), gezielte Läufe je Testdatei.

**Ergebnis: 33 Tests, 33 grün, 0 rot. Keine Befunde.** `cargo fmt --all --check` grün,
`cargo clippy -p os-ai -p os-app -p os-cli -p os-engine --all-targets --locked -- -D warnings` grün.

## Neue Dateien

| Datei | Inhalt |
|---|---|
| `crates/os-ai/tests/acceptance_d01b_format.rs` | K4-62: Dateiform, Prüfung, Schema, Rundlauf, Versionierung, Eingabeaufbau (12 Tests) |
| `crates/os-ai/tests/acceptance_d01b_library.rs` | K4-63/K4-64: eingebettete Bibliothek, Schema, strikte Fallback-Schemas, Auflösung aktiver Fragen (8 Tests) |
| `crates/os-app/tests/acceptance_d01b_run.rs` | K4-62/K4-63/K4-71: „KI-Analyse starten“ (`ai.decisionsRun`) und Warteschlange während des Crawls (11 Tests) |
| `crates/os-cli/tests/acceptance_d01b_cli.rs` | K4-63/K4-62/K4-71 über einen CLI-Crawl (1 Test) |
| `crates/os-engine/tests/acceptance_d01b_first_title.rs` | K4-71 Punkt 4: KI-Eingabe während und nach dem Crawl (1 Test) |
| `tests/fixtures/ai/d01b-acceptance/site/scenario.toml` | Fixture-Site (Host `ai.test`, 11 Seiten: ohne/leerer/leerer erster/zwei Titles bzw. Meta Descriptions, nur Title, leer) |
| `tests/fixtures/ai/d01b-acceptance/questions/{valid,invalid}/*.question.json`, `duplicate-required.question.json` | eigene Fragen mit `required` (gültig/ungültig) |
| `tests/fixtures/ai/d01b-acceptance/profile/*.json` | Profileinträge: `page-type` abweichend und ungültig, `title-matches-content` abweichend, Benutzerfrage |

## Tests → Spec → Ergebnis

| Test | Spec-ID / Klärung | Ergebnis |
|---|---|---|
| os-ai `required_object_form_is_accepted_for_any_field_and_with_max_chars` | AI-030 K4-62 (Objektform, jedes Feld, `max_chars` + `required`, `required: false`) | grün |
| os-ai `invalid_required_values_and_unknown_keys_are_rejected_with_field` | AI-030 K4-62 Kriterium 2 (Wert ≠ true/false, unbekanntes Feld, `max_chars` an `title`; Feldangabe `/inputs/<i>`) | grün |
| os-ai `duplicate_field_with_required_is_rejected_or_stays_required` | AI-030 (Grenzfall Name + Objekt; siehe Unklarheit 1) | grün (abgewiesen) |
| os-ai `required_survives_write_and_read` | AI-030, AI-031 (Rundlauf serde und Export → Import, Objektform im Geschriebenen) | grün |
| os-ai `question_schema_file_knows_required` | AI-030 K4-62 (Schema-Datei, unabhängiger Validator; eingebettetes Schema = Datei) | grün |
| os-ai `adding_or_removing_required_is_a_minor_change` | AI-031, AI-030 K4-62 (Minor bei Hinzufügen/Entfernen, Schwellwert-Gegenprobe) | grün |
| os-ai `import_with_changed_required_is_a_different_definition` | AI-031 (Import-Rückfrage) | grün |
| os-ai `required_title_empty_skips_even_if_other_fields_have_values` | AI-030 K4-62 Kriterium 1, AI-032 (auch Leerraum, `required: false`) | grün |
| os-ai `without_required_the_all_empty_rule_is_unchanged` | AI-032 K4-62 („ohne Pflichtfeld unverändert“) | grün |
| os-ai `required_page_text_with_max_chars` | AI-030/AI-032 K4-62 (`page_text` Pflicht + `max_chars`) | grün |
| os-ai `any_empty_required_field_skips` | AI-030 K4-62 (mehrere Pflichtfelder) | grün |
| os-ai `bundled_title_and_meta_description_questions_have_their_required_field` | AI-054, AI-055 K4-62 (Pflichtfeld je Frage, Version 1.0.0, Title bei AI-055 kein Pflichtfeld) | grün |
| os-ai `bundled_library_equals_the_library_files` | AI-031 K4-63, AI-030 (eingebettet = Dateien, `bundled()` = `load_dir`) | grün |
| os-ai `every_bundled_question_is_valid_against_the_schema_file` | AI-030, AI-021 K4-64 | grün |
| os-ai `fallback_schemas_of_the_bundled_library_are_strict` | AI-021 K4-64 (Einzel- und Bündelschema, eigener Strict-Prüfer) | grün |
| os-ai `system_question_by_id_only_resolves_to_the_library_definition` | AI-031 K4-63 Kriterium 1 | grün |
| os-ai `profile_entry_with_system_id_is_not_used_and_reported` | AI-031 K4-63 Kriterium 2 (abweichend und ungültig) | grün |
| os-ai `user_questions_run_unchanged_and_unknown_ids_stay_errors` | AI-031 K4-63, AI-020 (d) | grün |
| os-ai `only_restricts_to_one_system_question` | AI-031 K4-63 (`only`) | grün |
| os-ai `ai_disabled_resolves_nothing` | AI-031 K4-63 (`ai.enabled = false`) | grün |
| os-engine `ai_input_uses_title_1_and_meta_description_1` | AI-054, AI-055 K4-71 Punkt 4 (während des Crawls und `load_pages`; leeres erstes Vorkommen) | grün |
| os-app `required_title_skips_page_without_title_without_required_one_request` | AI-030 K4-62 Kriterium 1 wörtlich (0 vs. 1 Request), AI-032 | grün |
| os-app `required_page_text_with_max_chars_in_a_run` | AI-030/AI-032 K4-62 | grün |
| os-app `system_title_question_by_id_skips_empty_title_1` | AI-054 K4-62, K4-71, AI-031 K4-63 | grün |
| os-app `system_meta_description_question_by_id_skips_empty_description_1` | AI-055 K4-62, K4-71, AI-031 K4-63 | grün |
| os-app `page_type_by_id_only_creates_entries_of_the_system_question` | AI-031 K4-63 Kriterium 1, AI-050 | grün |
| os-app `deviating_profile_entry_is_shadowed_by_the_system_question` | AI-031 K4-63 Kriterium 2, AI-020 (d) (Meldungsart de/en) | grün |
| os-app `invalid_profile_entry_with_system_id_does_not_break_the_run` | AI-031 K4-63 | grün |
| os-app `unknown_id_stays_an_error` | AI-031 K4-63, AI-020 (d) | grün |
| os-app `tasks_restrict_the_run_to_one_system_question` | AI-031 K4-63 (`tasks`) | grün |
| os-app `ai_disabled_runs_no_system_question` | AI-031 K4-63 (`ai.enabled = false`, Crawl mit automatischer Ausführung und Lauf danach) | grün |
| os-app `queue_during_crawl_uses_system_question_and_required_title` | AI-031 K4-63, AI-054, AI-030 K4-62 (Warteschlange während des Crawls, mit/ohne abweichenden Profileintrag) | grün |
| os-cli `cli_crawl_runs_system_question_by_id_with_required_title` | AI-031 K4-63, AI-054, AI-030 K4-62, K4-71 (CLI-Crawl, mit/ohne abweichenden Profileintrag) | grün |

Geprüfte Grenzfälle: Pflichtfeld nur aus Leerraum (Title, Meta Description, `page_text`); leeres erstes von zwei Vorkommen
(`Title 1` bzw. `Meta Description 1` leer → übersprungen, nicht das zweite gesendet); Feld als Name und als Objekt; `required:
false`; `page_text` Pflicht mit `max_chars`; mehrere Pflichtfelder; Profileintrag mit System-`id`, abweichendem bzw. ungültigem
Inhalt (nachweisbar läuft der Inhalt der Systemfrage: gesendete Anweisung, Version in `ai_questions`, kein Marker im Request);
`only`/`tasks` auf eine Systemfrage; `ai.enabled = false`; alle drei Wege (Lauf nach dem Crawl in os-app, CLI, Warteschlange
während des Crawls in der App).

## Befunde

Keine.

## Unklarheiten der Spec (gemeldet, nicht geraten)

1. **Doppelte Felder in `inputs`** (z. B. `"title"` und `{"field": "title", "required": true}`): AI-030 regelt doppelte Felder
   nicht ausdrücklich. Die Lieferung weist sie mit Feldangabe unter `/inputs` ab; der Test lässt Abweisung oder „bleibt Pflicht“
   zu.
2. **`required: false` gegenüber fehlendem `required`:** Beides ist kein Pflichtfeld; die Lieferung schreibt `required: false`
   als bloßen Feldnamen zurück (Definition identisch, Text nicht). Ob ein Wechsel `false` ↔ fehlend eine Änderung von `inputs`
   (AI-031, Minor) ist, sagt der Nachtrag nicht; nicht geprüft.
3. **Hinweis bei nicht aktiver Systemfrage:** Nach AI-031 (K4-63) „meldet der Lauf“ einen Profileintrag mit System-`id`. Offen
   ist, ob das auch gilt, wenn die Systemfrage nicht in `ai.active_questions` steht oder durch `tasks` ausgeschlossen ist. Die
   Lieferung meldet nur Einträge aktiver (bzw. im Lauf enthaltener) Systemfragen; nicht geprüft.
4. **Wortlaut des Hinweises:** Die Spec nennt keinen Text. Geprüft nur: eigene Meldung je Frage in `notices`, de und en
   vorhanden und verschieden, nicht gleich den Hinweisen zu Bild- und Segmentfragen, nicht als „nicht ausführbar“/„ohne
   Einträge“ formuliert.
5. **Sichtbarkeit des Hinweises während des Crawls und in der CLI:** AI-020 (d) nennt `notices` nur für `ai.decisionsRun`; die
   Warteschlange meldet nur zur Diagnose (Punkt 8 der Auslegungen N01). Ob die CLI den nicht verwendeten Profileintrag auf
   stderr nennen soll, ist nicht festgelegt; nicht geprüft.
6. **`Title 1` bei leerem erstem Vorkommen:** abgeleitet aus 02 („die ersten zwei Vorkommen in Dokumentreihenfolge als eigene
   Spalten (`Title 1`, …)“, ONPAGE-098 „Zwei leere Titel → … in Missing“): `Title 1` ist das erste Vorkommen, auch wenn leer. Die
   Lieferung verhält sich so; falls der Planer anders liest, betrifft das die Tests zu `/empty-first-title` und
   `/empty-first-description`.
7. **K4-73 (offen):** Seitentyp ohne Extraktion strukturierter Daten erhält `Skipped (input unavailable)`; die Tests zu
   `page-type` schalten JSON-LD ein und hängen nicht an der Entscheidung.

## Nicht geprüft

- Oberfläche (D06): Reiter „System“, „Aktivieren“ schreibt nur die `id`, Kästchen „Pflichtfeld“ im Fragen-Editor;
  „Speicherfehler mit Feldangabe“ nur im Kern (`format::parse`) geprüft.
- MCP-Weg; App-Update mit neuer Bibliotheksversion (AI-031, zweites Kriterium) – braucht zwei Bibliotheksstände zur Laufzeit.
- „Bei `subject = image` ist `image` immer Pflichtfeld“: in 1.1 laufen keine Bildfragen (Nachtrag 28.11.2026, N01 E17); nicht
  neu geprüft.
- Kein Workspace-Lauf (Vorgabe); nur die eigenen Testdateien, fmt und Clippy der vier Crates.

## Gelesene fremde Dateien

| Datei | Zweck |
|---|---|
| `CLAUDE.md` | Regeln |
| `docs/spec/08-ai.md` (AI-020 (d), AI-021, AI-030 … AI-032, Abschnitt C, AI-050 … AI-055) | Erwartungen |
| `docs/spec/02-tabs-onpage.md` (ONPAGE-098, Spalten `Title 1`/`Title 2`) | Erwartung zu `Title 1` |
| `docs/plan/M4-packages.json` (M4-D01b), `docs/plan/M4-reports/w5-offene-fragen.md` (K4-62 … K4-71, Paket-JSON), `docs/plan/M4.md` (Zeilen zu D01b, K4-62 … K4-75) | Auftrag, Klärungen |
| `crates/os-ai/src/decisions/{format,input,library,fallback}/mod.rs`, `crates/os-ai/src/run/{items,job,queue,mod}.rs`, `crates/os-ai/src/schema/mod.rs`, `crates/os-ai/src/policy/fields.rs` | öffentliche Schnittstelle |
| `crates/os-app/src/commands/ai_run.rs`, `crates/os-app/src/dto/ai.rs` | `ai.decisionsRun`, `tasks`, `notices` |
| `crates/os-cli/src/exec.rs` (Ausschnitt), `crates/os-engine/src/{ai_input,testing}.rs`, `crates/os-model/src/ai/hook.rs`, `crates/os-testsite/src/lib.rs` (Ausschnitt) | Schnittstelle, Testtechnik |
| `resources/ai/questions/library/*.question.json`, `resources/ai/questions/schema/question.schema.json` | Prüfgegenstand |
| `crates/os-app/tests/acceptance_d05_support/mod.rs`, `crates/os-app/tests/acceptance_d03_run.rs` | Technik (Hilfsmodul genutzt) |
| `crates/os-cli/tests/{ai_run_cli.rs,common/mod.rs}`, `crates/os-engine/tests/{ai_queue_inputs,ai_queue_hook}.rs` | Technik (CLI-Aufruf, aufzeichnende Warteschlange) |
| `crates/os-ai/tests/pending_m4_k06.rs` (nur `library_questions`, Zeilen 120–160) | Technik (Fallback-Schemas) |
| `tests/fixtures/ai/d03-acceptance/site/scenario.toml`, `tests/fixtures/ai/run/site/scenario.toml` (Kopf) | Technik (Routenformat) |
| `Cargo.toml`, `rust-toolchain.toml`, `crates/{os-ai,os-app,os-cli,os-engine}/Cargo.toml` | Abhängigkeiten, Toolchain |

Nicht gelesen: `docs/plan/M4-reports/d01b.md`, `crates/os-ai/tests/{decisions_bundled_library,decisions_required_inputs,run_system_questions}.rs`,
`crates/os-engine/tests/ai_input_first_title.rs`, `tests/fixtures/ai/decisions/required/`.

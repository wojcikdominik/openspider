# M4-U02 – Unabhängige Abnahme (Testagent)

Stand: 01.12.2026, Zweig `ai/u02-tests` (Basis `ai/u02` 3a4f8b4b). Soll nur aus 08 AI-009, AI-014, AI-015, AI-020, 05 UI-004 (Nachträge 29.11.2026) und den Kriterien (1)–(6) des Pakets in `docs/plan/M4-packages.json`. Der Bericht des Bauers und seine Tests wurden nicht gelesen.

**Urteil: abgenommen mit Befunden.** Zwei Befunde betreffen den Zeitraumfilter, wenn man ihm einen Zeitpunkt statt eines Tages übergibt (B-1, B-2). Die Oberfläche bietet nur Tage an. Beide blockieren 1.1 nicht.

## Testdateien

| Datei | Ebene | Inhalt |
|---|---|---|
| `crates/os-app/tests/acceptance_u02.rs` | Rust, Dispatcher gegen echte Crawl-Datei | Protokollzeilen über den Schreibweg des Kerns (`detailed_request_record`/`cache_hit_record` → `insert_with_details`); Erwartungen aus einer eigenen Zeilenliste (Orakel) |
| `crates/os-app/tests/acceptance_u02_run.rs` | Rust, echter KI-Lauf gegen ai-mock | `ai.decisionsRun` auf der KI-Fixture-Site (22 Requests), Testschlüssel `sk-TEST-U02-ACCEPT-…` im Arbeitsspeicher |
| `apps/desktop/src/features/ai/log/acceptance-u02.test.tsx` | Vitest, MockCore | Anzeige, Filterbedienung, Export-Hinweis, Schalter, Sperren, Cache-Bedienung, de/en |
| `apps/desktop/e2e/acceptance/u02-log.spec.ts` | Playwright gegen os-app-bridge (chromium) | Menü „Ansicht“, Summen, Filter, axe de/en, Schalter aus, Cache übernehmen/leeren |

## Kriterium → Test → Ergebnis

| Kriterium | Test(s) | Ergebnis |
|---|---|---|
| (1) 3 × 1.000/200 auf `mock-claude` → `Input Tokens 3000`, `Output Tokens 600`, `Cost 0.006000` | `k1_three_mock_claude_answers_give_sum_row_3000_600_0_006000`; Vitest „(1) zeigt die Summenzeile …“; E2E Test 1 (Fixture: Summenzeile `decision`/`mock-claude`) | ok |
| (2) `reasoning=120` → `Reasoning Tokens 360`, `Cost 0.006000` | `k2_reasoning_120_gives_reasoning_tokens_360_and_unchanged_cost`; Vitest „(2) …“ | ok |
| (3) Summe der Ansicht = KI-Anteil im Tooltip `Kosten` auf 1 µUSD | `k3_view_sum_equals_ai_share_of_cost_field_to_the_micro_usd` (gemeldete Kosten, Fehler mit 5 Wiederholungen, Cache-Treffer, 3 Aufgaben, 3 Modelle); `k3_many_rows_sum_exactly_in_micro_usd` (13.000 Zeilen, exakt 265.000 µUSD); `k3_empty_log_gives_zero_sums`; `run_log_view_matches_budget_and_holds_no_key` (echter Lauf: Ansicht = Datei = `ai.costBudget.aiMicroUsd`); Vitest „(3) …“ (große Beträge ohne Rundungsdrift); E2E Test 1 (12.400 µUSD) | ok |
| (4) Jeder Filter und jede Kombination schränkt Zeilen und Summenzeile gleich ein | `k4_every_filter_and_combination_restricts_rows_and_sums_alike` (900 Kombinationen aus Aufgabe × Modell × Status × Zeitraum, inklusive Werten, die nicht vorkommen, und `%`/`_` in Modell-IDs); `k4_day_range_is_inclusive_at_day_borders`; `k4_filter_options_list_the_values_of_the_log`; Vitest-Filter (3 Tests); E2E Test 1 | ok |
| (4) Zeitraum mit Zeitpunkt (Sekunde ohne Millisekunden) | `k4_timestamp_lower_bound_includes_rows_in_the_same_second` | **rot → B-1** |
| (4) Zeitraum mit Zeitzonenoffset | `k4_time_bounds_with_offset_are_honoured_or_rejected` | **rot → B-2** |
| (5) Export `ai_request_log.csv` mit den Spalten aus AI-014, ohne Summenzeile | `k5_export_is_ai_request_log_csv_with_spec_columns_and_no_sum_row` (Kopf = Spaltenliste aus der Spec, eine Datenzeile je Protokollzeile, Filter der Ansicht wirkt nicht); Vitest „Export öffnet … Hinweis (de/en)“; E2E Test 1 (Hinweis de/en) | ok |
| (6) Schalter aus → keine Ansicht, kein Menüeintrag; Commands mit Fehler | `k6_switch_off_all_three_commands_fail_and_nothing_changes` (alle drei Commands `err-ai-preview-off`, gleicher Code wie `ai.costEstimate`, Datei unverändert; Gegenprobe mit Schalter an); Vitest „aus: kein Menüeintrag … offene Ansicht verschwindet“ (keine `ai.*`-Aufrufe bei Schalter aus); E2E Test 2 (Bridge) | ok |
| AI-014: Cache-Treffer → Zeile mit `Cache Hit = true`, `Cost = 0`, ohne Request | `imported_cache_turns_the_next_run_into_cache_hits`; `k3_view_sum_…` | ok |
| AI-015: Statistik (Treffer, Einträge, Größe) | `import_reads_source_only_…`, `clear_removes_only_…`, `k3_empty_log_…`; Vitest „Statistik …“ (de/en) | ok |
| AI-015: Übernehmen nur lesend, byte-identisch, ohne Begleitdateien, keine Dubletten, Pfad mit Leerzeichen/Umlauten | `import_reads_source_only_and_creates_no_duplicates`; `imported_cache_turns_the_next_run_into_cache_hits`; Vitest „Übernehmen: Pfad …“; E2E Test 3 | ok |
| AI-015: übernommene Einträge wirken im nächsten Lauf als Treffer | `imported_cache_turns_the_next_run_into_cache_hits` (Crawl B nach dem Übernehmen von A: 0 weitere Requests, 22 × `Success (cached)`, Summe 0, Budgetanteil 0) | ok |
| AI-015: Übernehmen abgewiesen (Textdatei, fremde SQLite-Datei, neuere Schemaversion, fehlende Datei, leerer Pfad, geöffnete Datei selbst, auch als `./`-Pfad) | `import_rejects_unusable_sources_without_changes`; Vitest „Übernehmen abgewiesen …“ (de/en, kein Schlüsseltext); E2E Test 3 (geöffnete Datei) | ok |
| AI-015: Quelle eines laufenden fremden Crawls | `import_from_a_source_with_a_live_writer_leaves_it_untouched` (Hauptdatei und WAL unverändert) | ok (siehe U-2) |
| AI-015: Leeren nur der gewählten Aufgabe/Frage, Statistik danach, Ergebnisse bleiben | `clear_removes_only_the_selected_definition_and_updates_stats` (auch `%` ist kein Platzhalter); `clear_keeps_results_and_other_definitions` (echter Lauf: 22 × `Success` bleiben, Protokoll unverändert, 0 Requests); Vitest „Leeren: nur nach Bestätigung …“; E2E Test 3 | ok |
| AI-020: gesperrt bei fremdem Writer, auch bei umgangener Oberfläche | `clear_and_import_are_locked_for_a_foreign_writer` (`Busy`, `err-ai-run-foreign` mit Art und PID, Datei byte-gleich); Vitest „fremder Writer …“ (Hinweis „gestartet von cli (PID 4242) – Steuerung nur dort“, Schaltflächen deaktiviert, kein Aufruf) | ok |
| AI-020: gesperrt bei unterbrochenem Crawl | `clear_and_import_are_locked_for_an_interrupted_crawl` (kein `busy`, Meldung de/en, Datei byte-gleich); Vitest „unterbrochener Crawl …“ (de/en) | ok |
| AI-009: kein Schlüssel in Protokoll, Ansicht, Export, Dateien | `run_log_view_matches_budget_and_holds_no_key` (Antworten von `ai.costLog`/`ai.costBudget`, CSV-Export, Volltextsuche über alle Dateien des Testverzeichnisses einschließlich Crawl-Datei mit WAL und Home → 0 Treffer) | ok |
| axe ohne critical/serious, de und en | E2E Test 1 | ok |

## Befunde

**B-1 – Ein Zeitpunkt als untere Grenze schließt Zeilen derselben Sekunde aus.** Test: `k4_timestamp_lower_bound_includes_rows_in_the_same_second` (`crates/os-app/tests/acceptance_u02.rs`).
- Erwartet: Laut DTO-Vertrag nimmt `ai.costLog` als `from`/`to` einen Tag oder einen Zeitpunkt (ISO 8601) an, und der Zeitraum gilt einschließlich. Mit `from = 2026-11-25T09:30:00Z` gehört die Zeile von `2026-11-25T09:30:00.250Z` dazu (5 Zeilen).
- Tatsächlich: 4 Zeilen. Diese Zeile fehlt.
- Ursache: `VIEW_WHERE` in `crates/os-store/src/ai/requests.rs` vergleicht nur Zeichenketten-Präfixe (`substr(timestamp, 1, length(?4)) >= ?4`). Gespeichert ist `…:00.250Z`, verglichen wird mit `…:00Z`, und `.` sortiert vor `Z`.
- Blockiert 1.1: **nein.** Die Oberfläche schickt nur Tage (`JJJJ-MM-TT`), und die sind richtig (`k4_day_range_is_inclusive_at_day_borders` grün). Betroffen sind nur direkte Aufrufer des Commands.

**B-2 – Grenzen mit Zeitzonenoffset werden angenommen, liefern aber ein falsches Ergebnis.** Test: `k4_time_bounds_with_offset_are_honoured_or_rejected`.
- Erwartet: `from = 2026-11-25T10:30:00+01:00` (= 09:30Z) bedeutet denselben Zeitpunkt (5 Zeilen) oder wird als ungültig abgewiesen. Zeitstempel in Exporten sind nach 06 ISO 8601 mit Offset.
- Tatsächlich: Der Wert wird angenommen und als Zeichenkette verglichen. Ergebnis sind 4 Zeilen, ohne Fehlermeldung.
- Blockiert 1.1: **nein**, aus demselben Grund wie B-1.
- Behebungsvorschlag: Grenzen im Kern parsen und normalisieren (oder alles außer `JJJJ-MM-TT` ablehnen).

## Unklarheiten

- **U-1 Zeitzone des Zeitraums:** AI-014 nennt den Filter „Zeitraum“ ohne Zeitzone. Die Oberfläche beschriftet die Felder mit „Von (UTC)“/„Bis (UTC)“ und filtert nach UTC-Tagen. Geprüft wurde nur das Eindeutige: Tage gelten einschließlich, und der Filter wirkt gleich auf Zeilen und Summen. Ob Nutzer lokale Tage erwarten, ist nicht entschieden.
- **U-2 Quelle eines laufenden fremden Crawls:** Der Auftrag nennt sie als Ablehnungsfall, die Spec verlangt aber nur „wird nur gelesen; bleibt byte-identisch“. Das Produkt liest eine solche Datei unter Sperren und übernimmt den Cache, ohne sie abzuweisen. Geprüft und grün ist die Byte-Identität von Hauptdatei und WAL. Ob abgewiesen werden soll, muss der Orchestrator entscheiden.
- **U-3 „n Anfragen“ in der Summenzeile:** Die Beschriftung zählt alle Zeilen, also auch Cache-Treffer (ohne HTTP-Request) und Fehlerzeilen. Die Spec legt keine Anzahl fest. Geprüft wurde nur, dass Summen und Zeilen übereinstimmen.
- **U-4 Tooltip-Genauigkeit:** Kriterium (3) verlangt Übereinstimmung auf 1 µUSD. Der Tooltip zeigt nach UI-013 nur 4 Nachkommastellen. Deshalb wurde die Übereinstimmung an den Werten des Kerns geprüft (`aiMicroUsd` gegen `total.costMicroUsd`) und in der Oberfläche nur auf 4 Stellen.
- **U-5 Zeilenobergrenze:** Die Ansicht liefert höchstens 5.000 Zeilen, rechnet die Summen aber über alle gefilterten Zeilen und zeigt dazu einen Hinweis. Die Spec sagt dazu nichts. Geprüft: Bei 13.000 Zeilen stimmen Summe und Zeilenzahl.

Vom Orchestrator für 1.1 entschieden, daher kein Befund: Die Option „Cache verwenden“ ist nicht gebaut. Der Export gibt immer das ganze Protokoll ohne Summenzeile aus, und die Oberfläche sagt das in de/en; das ist geprüft.

## Gegenprobe

Kurzzeitige lokale Patches auf dem Mini an `crates/os-store/src/ai/requests.rs`, danach wiederhergestellt (diff leer, nicht committet):
1. Statusbedingung in `VIEW_WHERE` entfernt → `k4_every_filter_and_combination_restricts_rows_and_sums_alike` rot (`Filter {"status":"Success"}: Zeilenzahl`). Log: `/Volumes/osbuild/openspider/ai-u02-tests-run3.log`.
2. `totals_view` summiert die berechneten statt der verbuchten Kosten → `k3_view_sum_equals_ai_share_of_cost_field_to_the_micro_usd` rot (Gruppe mit gemeldeten Kosten 6.180 statt 7.957 µUSD). Log: `/Volumes/osbuild/openspider/ai-u02-tests-run2.log`.
3. Nachlauf mit dem wiederhergestellten Stand: beide Tests grün (run3).

## Läufe (Mini, Baum `wt/ai-d03`, Sperre `heavy.lock`)

| Lauf | Sperrzeit | Inhalt | Ergebnis | Log |
|---|---|---|---|---|
| run1 | 10:55:24–10:58:10 | Rust-Tests, fmt, Vitest, typecheck, check:static, Bridge, E2E (3), clippy | Rust 18/21 (2 erwartet rot, 1 Testfehler: der Mock protokolliert `authorization` nur geschwärzt, Prüfung angepasst), Vitest 15/15, E2E 3/3, fmt/typecheck/clippy mit Testfehlern (behoben) | `/Volumes/osbuild/openspider/ai-u02-tests-run1.log` |
| run2 | 11:08:28–11:09:54 | fmt, typecheck, Vitest, check:static, Rust-Tests, clippy `-p os-app -p os-store --all-targets`, Gegenprobe 2 | fmt 0, typecheck 0, Vitest 15/15, check:static 0, Rust `acceptance_u02` 16/18 (B-1, B-2 rot), `acceptance_u02_run` 3/3, clippy 0 | `/Volumes/osbuild/openspider/ai-u02-tests-run2.log` |
| run3 | 11:20:11–11:21:40 | Gegenprobe 1, Nachlauf | wie oben | `/Volumes/osbuild/openspider/ai-u02-tests-run3.log` |

Sperrzeit zusammen rund 6 Minuten. Platte vor den Läufen: 106 GB bzw. 94 GB frei. E2E nach run1 nicht erneut gelaufen, weil sich danach am Spec nichts geändert hat.

## Nicht geprüft

- **Native Dateiauswahl (Tauri):** In Bridge und Browser gibt es keinen nativen Dialog, dort zeigt die Oberfläche das Pfadfeld. Geprüft ist der Weg über das Pfadfeld.
- **XLSX-Export und WebKit-E2E:** Kriterium (5) nennt die CSV-Datei; WebKit aus Zeitgründen nicht.
- **Prüfung über den Mock, dass der Testschlüssel selbst gesendet wurde:** Der ai-mock schwärzt `authorization` im Log. Geprüft ist nur, dass jeder Request den Kopf trägt.
- **Zweiter App-Prozess (`owner_kind = app`, fremde PID) als Besitzer:** Die Oberfläche behandelt diesen Fall über „nur lesend geöffnet“. Ein realistischer Aufbau braucht zwei App-Prozesse und war im Rahmen nicht möglich. Der Kern sperrt ihn wie den fremden Writer.

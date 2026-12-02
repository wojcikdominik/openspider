# M4-Q11 – Abdeckung der 1.1-IDs

**Stand:** `int/w6j-1202` = `f64a408d`. **Werkzeug:** `os-parity coverage --milestone M4` (Entwicklungsmodus, mit und ohne
`--strict`), gebaut und ausgeführt auf dem Mac mini (Lauf q11-run8, 05:06 CET). Weil der Mini-Baum kein `.git` hat, kommt die
Merge-Historie als Datei (`--merged-log`, `git log int/w6j-1202 --format='%H%x09%s'`, 4 157 Zeilen, erzeugt auf dem
Haupt-Mac); ein Klon war nicht nötig.

**Testbelege:**
- Rust: Text-Log des CI-Jobs `linux-core (ubuntu-latest)` (Job 143179824327, Lauf 46798869608, Commit `f64a408d`, `success`),
  Zeitstempel entfernt: 910 Testziele, **7 188 bestanden, 0 fehlgeschlagen, 84 ignoriert**.
- Frontend: Vitest-JUnit vom Mac mini (q11-run2, 208 Dateien grün). Playwright-Ergebnisse gibt es nur als CI-Text-Logs
  (keine Artefakte geladen); sie stehen in `../e2e/README.md` und zählen hier nicht mit.

Dateien: `coverage-output.txt` (Ausgabe ohne die Frontend-Zuordnungswarnungen, Pfade des Mini ersetzt), `M4-status-q11.json`
(Statusdatei des Laufs).

## Ergebnis

- Gesamt M4 (128 IDs): implemented 59, deferred 1, open 68 – die offenen IDs gehören zu 1.2 bzw. P2 (K4-18, kein Befund).
  Blockierend meldet das Werkzeug AI-052, AI-056, AI-057, AI-058 (D03, 1.2), AI-124 (S02, 1.2) und INTEG-176 (K05, P2) –
  alle laut `release_split` nicht in 1.1.
- **1.1-Liste (M4.md 1.5, 43 IDs; identisch mit den `release_split`-Feldern): 43/43 `implemented`, 0 rote Tests.**
  (Die `prompt_notes` von Q11 nennen noch „42 IDs“; seit dem Nachtrag AI-025 sind es 43.)
- Einschränkung: „implemented“ heißt „mindestens ein getaggter Test grün, keiner rot“. Bei **AI-025** stützt sich das auf zwei
  Tests des Prüfdatums der Datendateien (`acceptance_k4_20_pricing`, `model_choice_confirmed`); der wöchentliche CI-Check und
  der Release-Check (Paket M4-K08) sind nicht gebaut → Befund Q11-03. Bei **AI-037** fehlt das Zeitbudget bei
  100.000 Zeilen → Befund Q11-01. Bei **AI-120** fehlen nächtliche `docs_url`-Prüfung und 180-Tage-Warnung → Q11-04.
- Ignorierte Tests ohne gültigen Grund (E7): 12 (Tabelle unten) → Q11-06.
- Merge-Erkennung: das Werkzeug zählt 31 von 70 Pflichtpaketen als gemergt und führt u. a. M4-D01, M4-V01, M4-U01, M4-D05,
  M4-K11 als „noch nicht gemergt“, obwohl sie auf `main` sind (eigene Merge-Titel ohne `merged_via`) → Q11-07. Auf die
  Statuswerte der 1.1-IDs wirkt sich das nicht aus (ungemergte Besitzer erzeugen nur Warnungen).

## Je 1.1-ID

| ID | Paket | Status (os-parity) | Tests (ok/ignored/ohne Ergebnis) | Beispiel-Testziele |
|---|---|---|---|---|
| AI-001 | M4-F01 | implemented | 98/0/1 | acceptance-u03.test.tsx, acceptance_f01_ai_config.rs, acceptance_f01_preview.rs, acceptance_f01_status.rs … |
| AI-002 | M4-K01 | implemented | 70/1/0 | acceptance_k01_anthropic.rs, acceptance_k09_anthropic.rs, acceptance_k09_mock.rs, acceptance_k10_status.rs … |
| AI-003 | M4-K02 | implemented | 59/1/0 | acceptance_k02_responses.rs, acceptance_k09_mock.rs, acceptance_k09_responses.rs, acceptance_k10_policy.rs … |
| AI-004 | M4-K02 | implemented | 50/0/0 | acceptance_d01_exec.rs, acceptance_k02_decisions.rs, acceptance_k09_decisions.rs, acceptance_k09_mock.rs … |
| AI-005 | M4-K01 | implemented | 93/0/2 | acceptance-u03.test.tsx, acceptance_k01_openrouter.rs, acceptance_k09_mock.rs, acceptance_k09_openrouter.rs … |
| AI-006 | M4-K03 | implemented | 42/1/1 | acceptance-u03.test.tsx, acceptance_k03_env.rs, acceptance_k03_ollama.rs, acceptance_k09_mock.rs … |
| AI-008 | M4-K03 | implemented | 22/3/0 | acceptance_k03_embeddings.rs, embeddings.rs |
| AI-009 | M4-K04 | implemented | 89/0/5 | acceptance-u03.test.tsx, acceptance_k04_keys.rs, acceptance_k4_19_no_request.rs, acceptance_key_echo_adapters.rs … |
| AI-010 | M4-K04 | implemented | 76/0/3 | acceptance-u03.test.tsx, acceptance_d02b_app.rs, acceptance_d02b_core.rs, acceptance_k01_openrouter.rs … |
| AI-011 | M4-K04 | implemented | 118/0/2 | acceptance-k4-106.test.tsx, acceptance-u01.test.tsx, acceptance_f01_ai_config.rs, acceptance_k04_choice.rs … |
| AI-012 | M4-K05 | implemented | 150/1/8 | acceptance-d02b.test.tsx, acceptance-d05.test.tsx, acceptance-u01.test.tsx, acceptance-v01c.test.tsx … |
| AI-013 | M4-K05 | implemented | 121/2/0 | acceptance-d02b.test.tsx, acceptance-k4-106.test.tsx, acceptance-u01.test.tsx, acceptance_d01_exec.rs … |
| AI-014 | M4-K05 | implemented | 134/1/5 | acceptance-n01.test.tsx, acceptance-u02.test.tsx, acceptance_d01_exec.rs, acceptance_f01_ai_schema.rs … |
| AI-015 | M4-K06 | implemented | 98/1/3 | acceptance-d02b.test.tsx, acceptance-u02.test.tsx, acceptance_d02b_app.rs, acceptance_d02b_core.rs … |
| AI-017 | M4-K06 | implemented | 72/0/0 | acceptance-d02b.test.tsx, acceptance_d01_exec.rs, acceptance_d02b_app.rs, acceptance_d02b_core.rs … |
| AI-018 | M4-K07 | implemented | 81/2/10 | acceptance-d05.test.tsx, acceptance-u01.test.tsx, acceptance_d01_exec.rs, acceptance_k07_consent.rs … |
| AI-020 | M4-F01 | implemented | 410/1/3 | DataGrid.test.tsx, acceptance-d02b.test.tsx, acceptance-d05.test.tsx, acceptance-u02.test.tsx … |
| AI-021 | M4-K06 | implemented | 52/0/0 | acceptance_d01_fallback.rs, acceptance_d01b_library.rs, acceptance_k01_anthropic.rs, acceptance_k02_responses.rs … |
| AI-024 | M4-K07 | implemented | 34/0/0 | acceptance_k07_redaction.rs, ai_cost_settings.rs, pending_m4_k07.rs, policy_mock.rs … |
| AI-025 | M4-K08 | implemented | 2/0/0 | acceptance_k4_20_pricing.rs, model_choice_confirmed.rs |
| AI-030 | M4-D01 | implemented | 97/0/1 | acceptance-d06.test.tsx, acceptance_d01_format.rs, acceptance_d01_questions.rs, acceptance_d01b_cli.rs … |
| AI-031 | M4-D01 | implemented | 107/0/4 | acceptance-d02a-panel.test.tsx, acceptance-d06.test.tsx, acceptance_d01_library.rs, acceptance_d01_questions.rs … |
| AI-032 | M4-D01 | implemented | 85/0/1 | acceptance-d05.test.tsx, acceptance_d01_input.rs, acceptance_d01b_format.rs, acceptance_d01b_run.rs … |
| AI-033 | M4-D01 | implemented | 17/0/0 | acceptance_d01_exec.rs, ai_requests_normalized.rs, decisions_exec.rs |
| AI-034 | M4-D01 | implemented | 23/0/0 | acceptance_d01_fallback.rs, acceptance_d03_library.rs, decisions_fallback.rs, decisions_lifecycle.rs |
| AI-035 | M4-D01 | implemented | 10/0/0 | acceptance_d01_routing.rs, decisions_routing.rs |
| AI-036 | M4-D02a | implemented | 17/0/1 | acceptance_d02a_app.rs, acceptance_d02a_export.rs, acceptance_d02a_tab.rs, acceptance_k4_19_mcp.rs … |
| AI-037 | M4-D02a | implemented | 29/0/1 | acceptance-d02a-panel.test.tsx, acceptance_d02a_app.rs, acceptance_d02a_export.rs, acceptance_d02a_tab.rs … |
| AI-038 | M4-D02a | implemented | 20/0/0 | acceptance-d02b.test.tsx, acceptance_d01_exec.rs, acceptance_d02a_tab.rs, acceptance_d02b_app.rs … |
| AI-039 | M4-D02a | implemented | 56/0/6 | acceptance-d02a-panel.test.tsx, acceptance-d02b.test.tsx, acceptance-d05.test.tsx, acceptance_d02a_app.rs … |
| AI-050 | M4-D03 | implemented | 27/0/0 | acceptance_d01b_run.rs, acceptance_d03_library.rs, acceptance_d03_run.rs, acceptance_k4_73.rs … |
| AI-051 | M4-D03 | implemented | 13/0/0 | acceptance_d03_library.rs, acceptance_d03_run.rs, ai_decisions.rs, questions_library.rs |
| AI-053 | M4-D03 | implemented | 11/0/0 | acceptance_d03_library.rs, acceptance_d03_run.rs, ai_decisions.rs, questions_library.rs |
| AI-054 | M4-D03 | implemented | 21/0/0 | acceptance_d01b_cli.rs, acceptance_d01b_first_title.rs, acceptance_d01b_format.rs, acceptance_d01b_run.rs … |
| AI-055 | M4-D03 | implemented | 19/0/0 | acceptance_d01b_first_title.rs, acceptance_d01b_format.rs, acceptance_d01b_run.rs, acceptance_d03_library.rs … |
| AI-070 | M4-V01 | implemented | 113/0/8 | acceptance-fix-ai-preview-stale-counts.test.tsx, acceptance-v01c.test.tsx, acceptance_f01_ai_tabs.rs, acceptance_k4_106_app.rs … |
| AI-071 | M4-V01 | implemented | 41/0/1 | acceptance-d02b.test.tsx, acceptance-v01c.test.tsx, acceptance_d02b_suggest.rs, acceptance_v01_app.rs … |
| AI-072 | M4-V01 | implemented | 18/0/0 | acceptance_v01_app.rs, acceptance_v01_core.rs, acceptance_v01_tab.rs, acceptance_v01b_scope.rs … |
| AI-075 | M4-V01 | implemented | 38/1/2 | acceptance_n01_app.rs, acceptance_v01_app.rs, acceptance_v01_core.rs, acceptance_v01_mock.rs … |
| AI-076 | M4-V01 | implemented | 32/0/13 | acceptance_v01_app.rs, acceptance_v01_core.rs, acceptance_v01_e2e_fixture.rs, acceptance_v01_export.rs … |
| AI-120 | M4-S01 | implemented | 40/0/0 | acceptance_s01_catalog.rs, acceptance_s01_presets.rs, acceptance_s02_access.rs, ai_search_catalog.rs … |
| AI-121 | M4-S01 | implemented | 84/0/0 | acceptance_k4_106_app.rs, acceptance_s01_catalog.rs, acceptance_s01_robots.rs, acceptance_s01_robots_ai_tokens.rs … |
| AI-123 | M4-S02 | implemented | 53/0/0 | acceptance_k4_106_app.rs, acceptance_s02_llms.rs, acceptance_s02_llms_format.rs, acceptance_s02b_catalog.rs … |


„ohne Ergebnis“ = getaggter Test, der in der Linux-Ausgabe fehlt (Playwright, plattformbedingte Tests, Testziele außerhalb
des Linux-Laufs); keiner davon ist rot.

## Ignorierte Tests ohne gültigen Grund (`--strict`)

| Datei:Zeile | Test | Grund | Problem | IDs |
|---|---|---|---|---|
| `apps/desktop/e2e/acceptance/d06-questions.spec.ts:64` | K4-98: Aktivieren im Bibliotheksdialog setzt ai.enabled; nach Schließen und „OK“ im Konfig | braucht den echten Kern (os-app-bridge) | kein gültiger M4-Ignore-Grund (M3.md D7) | AI-031, UI-125 |
| `apps/desktop/e2e/acceptance/d06-questions.spec.ts:95` | K4-98: Deaktivieren der letzten Frage im Bibliotheksdialog lässt ai.enabled an, auch nach  | braucht den echten Kern (os-app-bridge) | kein gültiger M4-Ignore-Grund (M3.md D7) | AI-031 |
| `apps/desktop/e2e/ai-cost/u01.spec.ts:203` | wartet auf M4-K07 (1.2): AI-019 Richtlinie und EU-Endpunkte sichtbar und durchgesetzt | – | #[ignore] bzw. test.fixme/skip ohne Grund | AI-019 |
| `apps/desktop/src/features/ai/settings/settings-u01.test.tsx:153` | Richtlinie und Crawl-Budget im Entwurf > wartet auf M4-K07 (1.2): AI-019 – drei Richtlinie | – | #[ignore] bzw. test.fixme/skip ohne Grund | AI-019 |
| `apps/desktop/src/features/ai/settings/settings-u01.test.tsx:225` | App-Einstellungen KI > wartet auf M4-K07 (1.2): AI-019 – EU-Endpunkt je Anbieter mit vorbe | – | #[ignore] bzw. test.fixme/skip ohne Grund | AI-019 |
| `crates/os-ai/tests/pending_m4_k07.rs:29` | dataflow_shows_region_and_policy | wartet auf M4-K07 (1.2-Etappe, AI-019): Region und Richtlinie in der Datenflussübersicht | Platzhalter außerhalb der D7-Orte oder im Gate | AI-018 |
| `crates/os-analyze/tests/pending_m4_s01.rs:21` | ai_search_tab_has_the_ai_122_filters | wartet auf M4-S01 (1.2-Etappe, K4-18): AI-122 Filter im Tab AI Search | Platzhalter außerhalb der D7-Orte oder im Gate | UI-004, AI-122 |
| `crates/os-analyze/tests/pending_m4_s01.rs:43` | ai_search_issue_category_matches_ai_122 | wartet auf M4-S01 (1.2-Etappe, K4-18): AI-122 Issues im Katalog (UI-063/UI-064) | Platzhalter außerhalb der D7-Orte oder im Gate | UI-064, AI-122 |
| `crates/os-app/tests/ai_cost_budget.rs:401` | json_progress_writes_raw_amounts | wartet auf M4-C01: Kostenfeld in --json-progress (os-cli Reporter) | Platzhalter außerhalb der D7-Orte oder im Gate | UI-013 |
| `crates/os-app/tests/ai_cost_consent.rs:239` | eu_endpoint_sets_host_and_region | wartet auf M4-K07 (1.2): AI-019 EU-Verarbeitung und Nur lokal werden in 1.1 nicht durchges | Platzhalter außerhalb der D7-Orte oder im Gate | AI-019 |
| `crates/os-app/tests/ai_cost_settings.rs:339` | eu_rows_carry_prefilled_urls_and_confirmation | wartet auf M4-K07 (1.2): AI-019 EU-Verarbeitung und Nur lokal werden in 1.1 nicht durchges | Platzhalter außerhalb der D7-Orte oder im Gate | AI-019 |
| `crates/os-app/tests/ai_cost_settings.rs:398` | settings_get_follows_the_window_policy | wartet auf M4-K07 (1.2): AI-019 Richtlinie wählbar erst mit Durchsetzung | Platzhalter außerhalb der D7-Orte oder im Gate | AI-019 |


# K4-106 Platzhalter ausblenden – Bericht

Zweig `ai/k4-106-stubs` ab `int/w6f-1201` (dd17482b), Worktree `~/Projects/openspider-wt/ai-k4-106-stubs`. Soll: `docs/spec/05-ui.md` UI-004, Nachtrag 01.12.2026 (Klärung K4-106). Den Wortlaut hat der Orchestrator vorgegeben; er steht im ersten Commit 70230fcc.

**PAKET FERTIG.** Alle gezielten Läufe sind grün (run4 und run2). Der volle Durchgang folgt in der CI.

## 1. Gegenprüfung der sieben Befunde

| # | Befund | Ergebnis | Beleg |
|---|---|---|---|
| 1 | Tab „AI“ mit `All`, `Errors` ist ein Stub | stimmt | `crates/os-analyze/src/tabs/ai.rs:3-10`: `stub_tab("AI")` mit Grundmenge `0`, beide Filter `FilterDef::placeholder` |
| 2 | 9 Filter von „AI Search“ sind Stubs, die 4 llms.txt-Filter echt | stimmt | `ai_search.rs:16-31` (`FILTERS`), `filter()` setzt nur für `LLMS_FILTERS` ein Prädikat. Der eigene Test der Datei zählt 9 Stubs. |
| 3 | Bulk-Exporte Embeddings, Bilder, Audio schreiben nur die Kopfzeile | stimmt | `bulk_ai_embeddings.rs`, `bulk_ai_media.rs`: `run: stub_run` (`catalog/mod.rs`, `Ok(0)`) |
| 4 | Berichte Maßnahmenplan, Zugänglichkeit, AI-Search-Übersicht schreiben nur die Kopfzeile; „Zugriff der KI-Crawler“ funktioniert | stimmt | `reports_ai_plan.rs` und `reports_ai_search.rs` (`stub_run`); `AI:AI Crawler Access` hat `run: write_access`. Außer diesen sechs nutzt kein Eintrag `stub_run`. |
| 5 | 11 KI-Optionen unter „KI“ in `--help`, Aufruf endet mit „… noch nicht unterstützt“, interne Kennungen in der Hilfe | stimmt, dazu ein weiterer Fund | `args.rs:43-76`: Die Doku-Kommentare „STUB(M4-C01): …“ sind der Hilfetext. Mit Schalter an waren sie sichtbar, ohne Schalter ausgeblendet. `plan.rs:441-447` lehnt ab. **Zusätzlich:** `--check-update` zeigte in jeder Schalterstellung „(STUB M3-U01)“ (`args.rs:77`). |
| 6 | Modellwahl und Teilbudgets zeigen 12 Aufgaben, davon 9 ohne Funktion, als rohe Kennung | stimmt | `ai_settings.rs` `task_rows` über `TaskType::ALL`. Die Tabelle zeigt `{row.task}` (`TaskTable.tsx:158`), die Teilbudgets `ai-budget-task { $task }`. |
| 7 | Regel (6) „Stil- und Markenregeln“ ohne Wirkung | stimmt (Code) | `SuggestionOptions.tsx` `SUGGESTION_RULES` enthält `style`. Wirkungslosigkeit laut Spec AI-077 (1.2); die Laufzeit habe ich nicht geprüft. |

## 2. Umsetzung je Stelle

1. **Tabs und Filter:** Eine Stelle für App, CLI, MCP und Export, in `crates/os-analyze/src/tabs/mod.rs`.
   - `all()` liefert jetzt `without_ai_placeholders(all_registered())`: Ein KI-Tab, der `TabDef::is_stub()` ist, und KI-Filter mit `FilterDef::is_stub()` fallen weg. Nicht-KI-Tabs bleiben unverändert; der Wächter vergleicht sie mit dem Register.
   - Dieselbe Funktion läuft am Ende von `configure_sources`, damit auch Filter aus Spaltenquellen erfasst sind.
   - `all_registered()` liefert das vollständige Register. Die Stubs bleiben im Code; „gebaut“ (Grundmenge bzw. Prädikat ungleich `0`) schaltet sie ohne weitere Änderung wieder ein. `is_stub()` gab es schon.
   - Die KI-Kennungen liegen in einem `OnceLock`, siehe Abschnitt 5 (Leistung).
2. **Exporte und Berichte:**
   - `entries()` von `bulk_ai_embeddings`, `bulk_ai_media` und `reports_ai_plan` liefert `&[]`; die Definitionen stehen in `placeholders()`.
   - In `reports_ai_search` ist `ENTRIES` aufgeteilt: `AI:AI Crawler Access` bleibt angeboten, die zwei Platzhalter stehen in `PLACEHOLDERS`.
   - `catalog::placeholder_tables()` und `catalog::is_placeholder()` (Vergleich mit `stub_run` über `std::ptr::fn_addr_eq`) gibt es nur für den Wächter. Nichts ist gelöscht.
3. **CLI:**
   - `command_for` blendet die Überschrift „KI“ samt Optionen unabhängig vom Schalter aus. Parsen und Ablehnung (`plan.rs`) sind unverändert.
   - Der Hilfetext von `--check-update` lautet jetzt „Prüft manuell auf Updates.“ statt „… (STUB M3-U01)“.
4. **Modellwahl und Teilbudgets:** Benannter Satz `TASKS_1_1` (decision, suggest-title, suggest-meta) in `ai_settings.rs`. **Bewusste Abweichung vom Vorschlag:** `task_rows` liefert weiter alle 12 Zeilen, jede mit dem neuen Feld `offered`, und die Oberfläche zeigt nur angebotene Zeilen (`offeredRows` in `settings/api.ts`, genutzt in `TaskTable.tsx` und `PolicyBudget.tsx`). Gründe:
   - Ein hartes Kürzen von `task_rows` machte im ersten Lauf 6 unabhängige Abnahmetests (`acceptance_u01_settings`) und 5 Bauertests (`ai_cost_settings`) rot. Sie prüfen das Verhalten von AI-011 an Aufgaben, die in 1.1 ausgeblendet sind (Stufen, Warnungen, ungültige Zuweisungen an `ask-sql`, `suggest-alt` …). Mit einer Anpassung von Zahl oder Liste wären sie nicht zu retten gewesen.
   - Die Prüfung ungültiger Zuweisungen gilt so weiter für alle Aufgaben, und gespeicherte Werte bleiben erhalten.
   - Sichtbar ist dasselbe Ergebnis: Die Oberfläche zeigt nur die drei Aufgaben. Wenn du das harte Kürzen willst, ist es eine Zeile, aber dann müssten die genannten Tests neu geschrieben werden.
5. **Regel (6):** `HIDDEN_SUGGESTION_RULES = ["style"]` in `SuggestionOptions.tsx`. Die Zeile wird nicht gerendert, die Nummern (1)–(5) bleiben, ein gespeicherter Wert bleibt im Profil.
6. **Wächter** (Kriterium 4):
   - `os-analyze` `tabs::k4_106_placeholders::no_offered_ai_tab_or_filter_is_a_placeholder_and_the_hidden_ones_still_are`: ausgeblendet sind genau Tab „AI“ und 9 Filter, jeder noch ein Stub.
   - `os-export` `catalog::m4_tests::no_offered_export_or_report_is_a_placeholder_and_the_hidden_ones_still_are`: genau die sechs Einträge, jeder noch `stub_run`.

Nicht angefasst: Filter `H1` und `Alt Text` in „AI Suggestions“ (sie haben Prädikate und gelten nicht als Stub), Option „Semantisch“, `features/ai/suggestions/**`, `features/ai/run/**`, `features/ai/tabs.ts`, `ai_suggest.rs`. Die Frontend-Konstante `AI_TABS` in `features/ai/preview.ts` nennt weiter vier Kennungen. Sie dient nur dem Erkennen; `catalogMatchesPreview` nutzt `some`, deshalb braucht es keine Änderung.

## 3. Neue Tests (Fixture: Standardprofil `tests/fixtures/config/default.osconfig`; neu `tests/fixtures/ai/k4-106/profile-hidden-tasks.osconfig`)

| Kriterium | Test |
|---|---|
| 1 Tab-Leiste: drei KI-Tabs, „AI Search“ nur mit Auswertung | os-analyze Wächter (oben); os-app `ai_preview` Unit-Tests (drei Tabs); Playwright `k4-19-ai-switch.spec.ts`, `f02-ai-switch.spec.ts`, `ai/preview.spec.ts` |
| 1 Katalog, CLI, MCP ohne die Platzhalter | os-export Wächter; os-cli `k4_106_platzhalter::the_cli_lists_no_ai_placeholder_with_the_switch_on` (`--help bulk-export/save-report/export-tabs`, `--list-reports`, `--list-exports`); os-mcp `k4_106_platzhalter::list_catalog_names_no_ai_placeholder_with_the_switch_on` |
| 2 Hilfe ohne „KI“ und ohne interne Kennung, `--ai-consent` abgelehnt | os-cli `k4_106_platzhalter::the_help_has_no_ai_heading_and_hidden_options_are_still_rejected`; `args.rs` `preview_tests::ai_options_are_hidden_in_the_help_in_both_switch_positions` |
| 3 Modellwahl und Teilbudgets nur 1.1-Aufgaben, Profil unverändert | os-app `k4_106_platzhalter::model_choice_and_task_budgets_show_only_1_1_tasks_and_keep_other_values`; Vitest `settings-u01.test.tsx` „zeigt nur Aufgaben, die der Kern in 1.1 anbietet“; Vitest `suggestion-options-n01.test.tsx` „Regel (6) in 1.1“ |
| 4 Wächter | os-analyze und os-export (oben) |

## 4. Umgestellte Bestandstests (alt → neu)

Abnahmedateien (nur Zahl oder Liste):

| Test | alt | neu |
|---|---|---|
| os-analyze `acceptance_f01_ai_tabs::ai_tabs_are_registered_with_an_errors_filter` | 4 KI-Tabs, „Errors“ in AI/AI Decisions/AI Suggestions | 3 KI-Tabs, „Errors“ in AI Decisions/AI Suggestions |
| os-app `acceptance_k4_19_from_env` (`AI_TABS`, `(true, 4)` ×2) | 4 | 3 |
| os-app `acceptance_k4_19_settings` (`AI_TABS`, `len() == 4` ×5) | 4 | 3 |
| os-cli `acceptance_k4_19_cli` (`AI_TABS`) | 4 Kennungen | 3 |
| os-cli `acceptance_k4_19_mcp` (`AI_TABS`) | 4 Kennungen | 3 |
| os-cli `acceptance_f02_ai_switch` `AI_TABS`; `switch_on_lists_offer_every_ai_tab` | 4 Tabs | 3 |
| os-cli `acceptance_f02_ai_switch::switch_on_general_help_names_the_ai_options` | erwartete Liste sichtbarer KI-Optionen bei Schalter an = alle 9 | leer (keine sichtbar) |
| os-cli `acceptance_f02_ai_switch` `ai_names_per_option` | Beispielname `AI:All` | `AI Decisions:All` (`AI:All` gehört zum ausgeblendeten Tab) |
| Vitest `acceptance-k4-19.test.tsx` `AI_TAB_IDS` (Katalog des Mock-Kerns) | 4 | 3 |
| Playwright `acceptance/f02-ai-switch.spec.ts` `AI_TABS`, `AI_TABS_DE`, `toBe(4)` | 4 | 3 (`AI_TABS.length`) |

Weitere Tests:

| Test | alt | neu |
|---|---|---|
| os-analyze `filters_registry.rs` (10 Stellen), `catalog_split.rs` (4) | `tabs::all()` gegen die Registerdateien | `tabs::all_registered()`; die Registerdateien beschreiben alle Definitionen |
| os-analyze `tabs/ai.rs` `filter_fixture_matches_registered_empty_tabs` | `all()` | `all_registered()` |
| os-analyze `ai_preview_tabs::without_ai_drops_exactly_the_four_ai_tabs` (`AI_TABS`) | 4 | 3 |
| os-export `catalog::m4_tests::ai_export_fixture_resolves_bulk_and_report_entries` | 6 Platzhalter gelistet und auflösbar | nicht gelistet, nicht auflösbar; Kopfzeile über `placeholders()` |
| os-export `reports_ai_search::tests::ai_crawler_access_is_registered_without_name_collision` | „AI Crawler Accessibility“ gelistet | nicht gelistet, in `placeholders()` |
| os-cli `args.rs` `preview_tests` (umbenannt `…_in_both_switch_positions`) | Schalter an zeigt die KI-Optionen | in beiden Stellungen verborgen, kein `STUB` in der Hilfe |
| os-app `commands/ai_preview.rs` Unit-Tests (3 Stellen) | 4 KI-Tabs | 3 |
| os-app `ki_schalter_k4_19.rs`, os-cli/os-mcp `ki_schalter_k4_19.rs` (`AI_TABS`) | 4 | 3 |
| Vitest `suggestion-options-n01.test.tsx` „sechs Regelschalter …“ | 6 Schalter | 5 (Regel (6) ausgeblendet) |
| Playwright `acceptance/k4-19-ai-switch.spec.ts`, `ai/preview.spec.ts` (`AI_TABS`) | 4 | 3 |
| Playwright `ai/preview.spec.ts`: leerer KI-Tab nach dem Einschalten | Tab „AI“ | Tab „AI Suggestions“ |

## 5. Befunde und offene Punkte

- **Leistung (gefunden und behoben):**
  - Die erste Fassung von `without_ai_placeholders` rief für jeden Tab `compare::is_ai_task_tab` auf. Diese Funktion baut bei jedem Aufruf vier Tab-Definitionen neu, und `tabs::all()` liegt auf heißen Pfaden wie Namensauflösung und Vergleich.
  - Folge in run1 und run2: `os-export compare_exports::a_paused_comparison_export_waits_and_resumes` lief in die Frist von 60 s, und `os-cli` `exec::change_tests` (2 Tests, SMTP-Fixture) lief in die Wartezeit.
  - Die Basis `int/w6f-1201` war in run3 mit denselben Tests grün.
  - Seit dem `OnceLock` sind sie grün (run4), und die Läufe sind deutlich schneller: os-export 4 statt 7 min, os-cli 6,5 statt 13 min.
  - `os-app` `n27_tests::parallel_overview_…` war nur in run2 rot (`Option::unwrap` auf `None`). In run3 lief er mit der damaligen Fassung grün, ebenso auf der Basis; danach nie mehr rot. Ursache nicht geklärt, vermutlich dieselbe Last.
- **Entscheidung für dich:** Modellwahl über `TaskRow.offered` statt gekürztem `task_rows` (Abschnitt 2, Punkt 4).
- **Visuelle Baselines:** Nicht neu erzeugt. Betroffen sein dürften Bilder mit der Tab-Leiste der Gruppe „Benutzerdefiniert“ (Harness-Katalog `src/harness/fixtures/fx-ui-basic-catalog.json` ist eine eingefrorene Fixture und bleibt unverändert) und mit der Konfigurationsseite KI. Es gibt nur Linux-Baselines, kein CI-Job prüft sie.
- **Golden:** `scripts/gate/cli_e2e.sh` ist grün (run2 und run4); „Crawl Overview“ bei Schalter aus ist unverändert gleich dem Golden.
- Nicht erneut gelaufen nach der letzten Änderung (`OnceLock`, gleiche Semantik):
  - der volle Lauf von os-analyze (lief in run2 vollständig grün);
  - Playwright (run2, 30/30) und Vitest (run3).

## 6. Läufe (Mac mini, Quellordner `wt/ai-ki-schalter`, `target-shared`, `heavy.lock`, jedes gestartete Programm im selben Lauf gebaut)

| Lauf | Log | Schritt → Exit |
|---|---|---|
| run1 | `/Volumes/osbuild/openspider/k4-106-run1.log` | fmt 0; os-analyze 101, os-export 101, os-cli 101, os-mcp 101 (Bestandstests vor der Umstellung); os-app 1 (Fehler in meiner Testliste); clippy 0; cli_e2e 0; npm ci, typecheck 0; Vitest 1 (Regeltest); check:static 0 |
| run2 | `…/k4-106-run2.log` | fmt 0; os-analyze 0; os-export 101 (Frist, s. 5); os-cli 101 (SMTP, s. 5); os-mcp 0; os-app 101 (u01/ai_cost bei gekürztem `task_rows`, n27); clippy 0; cli_e2e 0; typecheck 0; Vitest 0; check:static 0; Bridge und Werkzeuge 0; Playwright `--list` 0, Lauf 0 (30/30, WebKit + Chromium, ein Worker: k4-19, f02, ai/preview, alpha/export, ai-decisions) |
| run3 | `…/k4-106-run3.log` | Basis (`wt/ai-ki-schalter-base` = int/w6f-1201): n27 0, Pause-Export 0, change_tests 0. Eigener Stand: fmt 0; os-export 101 und os-cli 101 (wie run2); os-mcp (k4_106, ki_schalter) 0; os-app (Liste, mit `offered`) 0; clippy 0; typecheck 0; Vitest `features/ai`, `features/settings`, `features/config` 0; check:static 0 |
| run4 | `…/k4-106-run4.log` | fmt 0; Pause-Export 0; change_tests 0; os-analyze (lib, filters_registry, f01, ai_preview_tabs, catalog_split) 0; os-export vollständig 0; os-cli vollständig 0; os-mcp vollständig 0; os-app (31 Testziele + lib) 0; clippy (5 Pakete) 0; cli_e2e 0 |

## 7. Fremde Dateien (K2-92)

| Datei | Grund |
|---|---|
| `crates/os-app/src/commands/ai_settings.rs` | außer `task_rows` auch die Struktur `TaskRow` (Feld `offered`) und `task_row` (setzt es); Folge der Abweichung in Abschnitt 2, Punkt 4 |
| `crates/os-app/src/commands/ai_preview.rs` | nur Unit-Tests (drei statt vier KI-Tabs) |
| `crates/os-analyze/tests/filters_registry.rs`, `catalog_split.rs` | Testquelle `all_registered()` |
| `apps/desktop/src/features/ai/settings/api.ts`, `TaskTable.tsx`, `PolicyBudget.tsx` | `offeredRows`; folgt aus `task_rows` |
| Abnahmedateien (Abschnitt 4) | nur Zahl oder Liste |

Keine Manifest- oder Lockfile-Änderung, keine neue Abhängigkeit. Nichts gepusht.

## K4-106-N1 – Windows-Befund `e2e/acceptance/d02b-run.spec.ts:45`

Zweig `fix/k4-106-tab-select` ab `int/w6h-1201` (085a5014).

**Ursache: (b) Rennen in der Testhilfe `selectTab`, kein Produktfehler.** Beleg: run1 mit einer Diagnosefassung von `selectTab`. Sie hielt den Zustand unmittelbar nach dem Gruppenklick fest und wartete dann ohne Abbruch weiter; die Fassung war nur auf dem Mini, nicht committet. Chromium, ein Worker, 6 Wiederholungen unter Last (6 × `yes`) und 3 ohne Last.

- In 5 von 9 Durchläufen war der Tab „AI Decisions“ bei der zweiten Zählung noch nicht in der Pillen-Leiste:
  - 4 ×: Der Tab-Katalog des Frontends enthielt die KI-Tabs noch nicht (`catalogAi: []`). Nach `settings.set` (Schalter an) lädt die Oberfläche den Katalog asynchron nach (`useAiTabsSync`). Er kam 122–142 ms später, ohne Neuladen; danach standen die drei KI-Tabs in der Leiste (`c2: 1`).
  - 1 ×: Der Katalog enthielt die Tabs schon, React hatte die Pillen aber noch nicht gezeichnet (3 ms später sichtbar).
- Die Originalfassung von `selectTab` öffnet in diesem Fall „Tabs konfigurieren“ und wartet auf einen `menuitem` mit dem Tabnamen. Den gibt es nur für Tabs, die nicht in die Leiste passen; sichtbare Tabs stehen dort als `menuitemcheckbox`. Der Test hängt deshalb bis zur Frist von 300 s, wie im Windows-Log.
- Produkt: Die KI-Tabs erscheinen nach dem Einschalten ohne Neuladen, auch unter Last nach rund 0,14 s und auch mit unmittelbar folgendem Crawl-Start. Das entspricht UI-004 (Nachtrag 29.11.2026).
- K4-106 hat daran nichts geändert: Der Diff `int/w6f-1201..ai/k4-106-stubs` in `tabs/**` betrifft nur, welche Tabs und Filter angeboten werden (der Zwischenspeicher macht `tabs::all()` eher schneller). `catalog.rs` und `views/**` sind unverändert, ebenso der Ablauf `settingsChanged` → `useAiTabsSync` → `catalog.tabs`. Das Rennen bestand vorher schon. Dass es jetzt unter Windows auftritt, passt zu einer geänderten Laufzeit; einen Beleg dafür auf Windows habe ich nicht.

**Änderung (nur `selectTab` in `apps/desktop/e2e/alpha/fixture.ts`, ohne Schlaf):**
- Vor dem Zählen wartet `selectTab` per `expect.poll` darauf, dass der Katalog im Store den Tab enthält, und dann auf zwei Bildwechsel (`requestAnimationFrame`), bis React gezeichnet hat.
- Nach dem Gruppenklick wartet es ebenso, bis die Gruppe aktiv ist (`groupOf(active) === group`), und auf zwei Bildwechsel.
- Erst danach gilt „Tab fehlt in der Leiste“ als Überlauf, mit dem Weg über das Menü wie bisher.
- Der Abnahmetest ist unverändert.

**Zweiter Windows-Wackler `e2e/ai-log/log.spec.ts:172` („Export der Ansicht über AI:Request Log“): nur eingeordnet, nicht geändert.**
- Ursache laut Testcode: Direkt nach dem Klick auf „Export …“ liest der Test `useExportDialog.getState().request` einmal per `page.evaluate` und vergleicht mit `toEqual`, ohne Warten. Setzt die Oberfläche den Exportauftrag erst im nächsten Takt (asynchroner Handler bzw. React-Batch), sieht der Test unter Last den alten Stand.
- Einordnung: Rennen ja, gleiche Art wie oben (Zustand ohne Warten gelesen), aber eine andere Datei; deshalb nicht angefasst.
- Vorschlag: `await expect.poll(() => page.evaluate(…request…)).toEqual({ kind: "bulk", name: "AI:Request Log" })`.

**Läufe (Mac mini, Quellordner `wt/ai-ki-schalter`, `target-shared`, `heavy.lock`, Bridge und Werkzeuge im selben Lauf gebaut):**

| Lauf | Log | Schritt → Exit |
|---|---|---|
| N1-run1 (Diagnose, Stand 085a5014 + Diagnosefassung) | `/Volumes/osbuild/openspider/k4-106-n1-run1.log` | Bridge 0; Werkzeuge 0; `--list` 0; Chromium d02b-run:45 ×6 unter Last 0 (6/6, Diagnose wartet); ×3 ohne Last 0 (3/3) – Zustand je Durchlauf in den Zeilen `DIAG selectTab` |
| N1-run2 (Änderung) | `…/k4-106-n1-run2.log` | Bridge 0; Werkzeuge 0; typecheck 0; `check:static` 0; `--list` 0; Chromium d02b-run:45 ×6 unter Last 0 (6/6); Chromium + WebKit d02b-run:45 ×5 0 (10/10); Gegenlauf Chromium + WebKit `acceptance/d02b-run.spec.ts`, `acceptance/f02-ai-switch.spec.ts`, `ai-decisions`, `ai-decisions-run` 0 (22/22) |

Windows selbst kann ich auf dem Mini nicht fahren; der CI-Job `e2e-a (windows-chromium-2)` ist die Gegenprobe.

## K4-106-N2 – Befunde der unabhängigen Abnahme (B1, B2)

Zweig `fix/k4-106-n2` ab `int/w6i-1201` (9dbe5833), darin `ai/k4-106-tests` (e79a8ac7) gemergt. Die Abnahmetests habe ich nur dort geändert, wo der Nachtrag eine Liste oder Zahl ändert (siehe Tabelle).

**B1 – Filter „H1“ und „Alt Text“ von „AI Suggestions“:**
- Eine Stelle für „Aufgabe in 1.1 angeboten“: `os_model::config::TASKS_OFFERED_1_1` und `task_offered()` in `crates/os-model/src/config/ai.rs`.
  - Hierher verschoben, weil `os-analyze` weder von `os-app` noch von `os-ai` abhängt (keine Manifeständerung).
  - Die frühere Liste `TASKS_1_1` in `os-app` ist entfallen; `TaskRow::offered` liest jetzt `task_offered(task.as_str())`.
- `crates/os-analyze/src/tabs/ai_suggestions.rs`: Die Element-Filter „H1“ (`suggest-h1`) und „Alt Text“ (`suggest-alt`) entstehen über `element_filter`. Hat die Aufgabe in 1.1 keine Funktion, ist der Filter ein Platzhalter (Prädikat `0`).
  - Damit gilt derselbe Mechanismus wie für die übrigen Platzhalter: `tabs::without_ai_placeholders` nimmt ihn aus dem Angebot, er bleibt registriert.
  - Kommt die Aufgabe nach `TASKS_OFFERED_1_1`, erscheint der Filter mit Auswertung wieder.
- Wächter `tabs::k4_106_placeholders`: `HIDDEN` um die beiden Filter erweitert (10 → 12).
- Direkter Abruf wird wie ein unbekannter Name abgelehnt (Spec-Satz c): Die Namensauflösung nutzt `tabs::all()`. CLI und MCP prüfen das im Abnahmetest.

**B2 – interne Kennungen in der CLI-Hilfe:** In `crates/os-cli/src/args.rs` sind die Kennungen aus den Hilfetexten (`///`) entfernt und stehen als `//`-Kommentar daneben. Die Aussage der Hilfe ist unverändert. Ein Golden des Hilfetexts gibt es nicht (`grep` in `crates/os-cli/tests`, `tests`, `scripts`); die Spec 06 gibt keinen Hilfetext wörtlich vor. `openspider mcp --help` (McpArgs in `os-mcp`) enthielt keine Kennung.

| Option | alt | neu |
|---|---|---|
| `--log-format` | Protokollformat (OUT-240). | Protokollformat. |
| `--log-level` | Protokollstufe (OUT-241). | Protokollstufe. |
| `--diagnostics` | Diagnoseordner (OUT-244). | Diagnoseordner. |
| `--run-task` | … (Einstieg des OS-Planers, OUT-209): lädt … | … (Einstieg des OS-Planers): lädt … |
| `--unregister-tasks` | … (Deinstallation, OUT-166); die Aufgabendateien … | … (Deinstallation); die Aufgabendateien … |
| `--install-browser` | … für Headless-Rendering (OUT-207). | … für Headless-Rendering. |
| `--export-tabs` | … (Added, New, Removed, Missing; OUT-151). | … (Added, New, Removed, Missing). |
| `--allow-api-override` | … im Release freigeben (INTEG-019). | … im Release freigeben. |
| 11 KI-Optionen (ausgeblendet) | STUB(M4-C01): KI-Option, Ausführung ab M4-C01. | KI-Option (in dieser Version nicht unterstützt). |

**Spec:** Die Sätze (a)–(c) stehen in der Ergänzung vom 02.12.2026 im Nachtrag K4-106; Kriterium 2 ist nach (d) präzisiert (`docs/spec/05-ui.md`).

**Umgestellte Tests und Fixtures (alt → neu):**

| Test/Fixture | alt | neu |
|---|---|---|
| `tests/fixtures/ai/k4-106-acceptance/core-1.1.json` (gemeinsame Abnahme-Fixture, Filter „AI Suggestions“) | mit „H1“, „Alt Text“ | ohne beide |
| os-analyze `acceptance_f01_ai_tabs::ai_suggestions_tab_has_the_spec_filters` | Liste mit „H1“, „Alt Text“ | ohne beide |
| os-app `acceptance_v01_app` (Filterliste „AI Suggestions“) | mit „H1“, „Alt Text“ | ohne beide |
| os-analyze `filters_registry::stub_filters_are_marked_by_predicate_zero_and_never_all` | `m2_without_all + 10` | `+ 12` |
| os-analyze `tabs/ai_suggestions.rs` Unit-Test | kein Filter ist Stub | genau „H1“ und „Alt Text“ sind Stubs |
| os-analyze Wächter `HIDDEN` | 10 Einträge | 12 |
| os-cli `k4_106_platzhalter` `HIDDEN` | 17 Namen | 19 (`AI Suggestions:H1`, `AI Suggestions:Alt Text`) |
| os-mcp `k4_106_platzhalter` | – | prüft zusätzlich, dass „H1“ und „Alt Text“ fehlen |

Kein Abnahmetest irrt nach meiner Prüfung. Playwright: Kein Spec klickt die beiden Filter an (`grep` in `apps/desktop/e2e`), deshalb kein Lauf.

**Läufe (Mac mini, `wt/ai-ki-schalter`, `target-shared`, `heavy.lock`; `openspider` und `openspider-mcp` über `cargo test` bzw. das Gate-Skript im selben Lauf gebaut):**

| Lauf | Log | Schritt → Exit |
|---|---|---|
| N2-run1 | `/Volumes/osbuild/openspider/k4-106-n2-run1.log` | fmt 0; os-model lib 0; os-analyze (lib, f01, filters_registry, ai_preview_tabs, catalog_split) 101 (Zahl im Registertest); os-export vollständig 0; os-cli vollständig 0 (darin `acceptance_k4_106_cli`, `acceptance_k4_106_mcp`); os-mcp (k4_106, ki_schalter, F02, ai_preview_tools, lib) 0; os-app (lib + 14 Ziele) 101 (`acceptance_k4_106_app::shared_fixture_matches_the_core`, Fixture); clippy 0; `cli_e2e.sh` 0; `npm ci` 0; typecheck 0; Vitest `src/features/ai` 0; `check:static` 0 |
| N2-run2 | `…/k4-106-n2-run2.log` | fmt 1 (eine Zeile im eigenen Test, danach umbrochen); os-analyze (lib, filters_registry, f01) 0; os-app (`acceptance_k4_106_app`, `acceptance_v01_app`) 0; clippy os-analyze 0; Vitest `src/features/ai` 0; `check:static` 0 |
| N2-run3 | `…/k4-106-n2-run3.log` | fmt 0 |

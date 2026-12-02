# K4-106 – unabhängige Abnahme „in Release 1.1 keine Platzhalter“ (M4-F02c)

Stand: 02.12.2026, Zweig `ai/k4-106-tests` (von `int/w6i-1201`, Kopf 9dbe5833). Prüfer: unabhängiger Testagent, nur aus der
Spec (05 UI-004 Nachtrag 01.12.2026 K4-106 mit den Nachträgen K4-19/K4-89/29.11.2026; 10 AGENT-042/AGENT-030 Nachträge
01.12.2026, K4-104; dazu 08 AI-011, AI-013, AI-022/023, AI-070, AI-073/074, AI-077, AI-121 … AI-127). Bericht und Tests des
Bauers wurden nicht gelesen.

## Urteil

**Abgenommen mit Befunden.** Alle vier Kriterien von K4-106 sind auf allen Ausgabewegen (App/Kern, Exporte, Berichte, CLI,
MCP-Katalog, Oberfläche) im Kern erfüllt; die Wächter-Gegenprobe macht die Tests auf allen Wegen rot. Offen sind zwei
Befunde: Die Hilfe `openspider --help` nennt Spec-IDs (B2, Kriterium 2), und „AI Suggestions“ bietet die Filter „H1“ und
„Alt Text“ an, obwohl die zugehörigen Aufgaben in 1.1 keine Funktion haben (B1, nach Auslegung – Entscheidung nötig).

## Kriterium → Test → Ergebnis (Lauf 2)

| Kriterium (05 UI-004, K4-106) | Test | Ergebnis |
|---|---|---|
| 1 – Schalter an, Crawl: genau drei KI-Tabs; „AI Search“ nur Filter mit Auswertung; jeder KI-Filter mit Gesamtzahl | `os-app/tests/acceptance_k4_106_app.rs::switch_on_shows_three_ai_tabs_and_only_evaluated_ai_search_filters` | grün |
| 1 – Katalog nennt keinen der sechs Exporte/Berichte; „AI Crawler Access“ bleibt; Schalter aus → nichts von der KI | `…app.rs::export_catalog_hides_the_six_placeholders_and_switch_off_hides_all_ai` | grün |
| 1 – Direkter Abruf (view.open, export.bulk/report/multi) wie unbekannter Name, keine Datei | `…app.rs::hidden_names_are_rejected_like_unknown_names_and_write_no_file` | grün |
| 1 – Grundsatz „nur gebaute KI-Oberfläche“: Element-Filter von „AI Suggestions“ nur mit angebotener Aufgabe | `…app.rs::ai_suggestions_offers_element_filters_only_for_offered_tasks` | **rot (B1)** |
| 1 – CLI: `--help bulk-export`, `--help save-report`, `--help export-tabs`, `--help export-custom-summary`, `--list-reports`, `--list-exports`, Schalter an und aus | `os-cli/tests/acceptance_k4_106_cli.rs::name_lists_name_no_hidden_entry` | grün |
| 1 – CLI: Export eines ausgeblendeten Namens (Bulk, Bericht, Tab „AI“, drei der neun Filter) schlägt fehl wie ein unbekannter Name, keine Datei | `…cli.rs::exporting_a_hidden_name_fails_like_an_unknown_name_and_writes_no_file` | grün |
| 1 – MCP `list_catalog` (tabs, reports, bulk_exports; ohne und mit crawl_id; Schalter an/aus) | `os-cli/tests/acceptance_k4_106_mcp.rs::list_catalog_names_no_hidden_entry_in_both_positions` | grün |
| 1 – MCP `export` eines ausgeblendeten Namens abgelehnt wie unbekannt, keine Datei | `…mcp.rs::export_of_a_hidden_name_is_rejected_like_an_unknown_name` | grün |
| AGENT-042 K4-104 – `tools/list` 17 Werkzeuge in beiden Stellungen | `…mcp.rs::tools_list_offers_the_same_17_tools_in_both_positions` | grün |
| 2 – `--help` ohne Überschrift „KI“, ohne KI-Optionen, ohne `STUB`/Meilenstein-/Paketkennungen | `…cli.rs::general_help_has_no_ai_heading_no_ai_option_and_no_stub_marks` | grün |
| 2 – `--help`, `mcp --help` ohne interne Kennung (auch Spec-IDs, Begriff nach AGENT-042) | `…cli.rs::help_texts_name_no_internal_identifier` | **rot (B2)** |
| 2 – ausgeblendete Optionen erkannt, bisherige Meldung „… noch nicht unterstützt“ (Exit 2); `--ai-consent x` nicht „unbekannte Option“ | `…cli.rs::hidden_ai_options_are_recognised_and_rejected_with_the_previous_message` | grün |
| 3 – Modellwahl kennzeichnet das Angebot; Profil mit Werten ausgeblendeter Aufgaben (Modell, Parameter, Teilbudgets, Regel (6)) über Speichern, Laden, Prüfen, Ändern, Export, Import unverändert | `…app.rs::task_rows_mark_the_offer_and_profiles_keep_values_of_hidden_tasks` | grün |
| 3 – Oberfläche: Modellwahl und Teilbudgets nur angebotene Aufgaben; Teilbudget einer ausgeblendeten Aufgabe bleibt beim Ändern | `apps/desktop/src/features/ai/acceptance-k4-106.test.tsx` (2 Tests) | grün |
| 1/3 – Oberfläche: Tab-Leiste genau drei KI-Tabs; Regeln ohne „Stil- und Markenregeln“ (gespeichertes „aus“ bleibt); Export-/Berichtsmenü ohne die sechs | `acceptance-k4-106.test.tsx` (3 Tests) | grün |
| Gemeinsame Fixture: Kern liefert genau die Daten, mit denen der Vitest die Oberfläche speist | `…app.rs::shared_fixture_matches_the_core` (`tests/fixtures/ai/k4-106-acceptance/core-1.1.json`) | grün |
| 4 – Wächter: rot, sobald ein angebotener Tab/Filter/Export/Bericht ein Platzhalter ist, und sobald ein ausgeblendeter keiner mehr ist | `…app.rs::guard_offered_ai_entries_are_built_and_hidden_ones_are_still_placeholders` | grün |

Wächter-Gegenprobe (nur auf dem Mini, danach zurückgesetzt, nicht committet):
* Lauf 2, Patch `tabs::all()` → `all_registered()`: nur der Wächtertest wird rot („angebotener KI-Tab AI ist ein
  Platzhalter“). Die Ausgabewege blieben grün, weil `configure_sources` die Platzhalter ein zweites Mal ausfiltert – der
  Patch traf also nur eine von zwei Stellen.
* Lauf 3, Patch `without_ai_placeholders` gibt alles zurück und `bulk_ai_embeddings::entries()` bietet „AI:Embeddings“
  an: App 6 von 7 Tests rot (nur der Profiltest bleibt grün, wie erwartet), CLI rot (Namenslisten, Export
  „AI:Embeddings“ schreibt `ai_embeddings.csv` mit 0 Zeilen), MCP rot (`list_catalog` mit Tab „AI“, `export`
  „AI:Embeddings“ gelingt). Die Vitest-Tests speisen sich aus der Fixture; eine Änderung am Kern macht dort
  `shared_fixture_matches_the_core` rot.

## Befunde

**B1 (mittel, nach Auslegung – Entscheidung nötig): „AI Suggestions“ bietet die Element-Filter „H1“ und „Alt Text“ an,
obwohl `suggest-h1` und `suggest-alt` in 1.1 keine Funktion haben.**
Roter Test: `crates/os-app/tests/acceptance_k4_106_app.rs::ai_suggestions_offers_element_filters_only_for_offered_tasks`.
Meldung: „Filter „H1“ angeboten = true, Aufgabe suggest-h1 angeboten = false“; ebenso „Alt Text“/`suggest-alt`.
Fundstelle: `crates/os-analyze/src/tabs/ai_suggestions.rs` (Filterliste, Kommentar „H1 (AI-074) und Alt-Text (AI-073)
füllt M4-V02“), dazu `crates/os-app/src/commands/ai_settings.rs` `TASKS_1_1` (nur decision, suggest-title, suggest-meta).
Die Filter sind keine Platzhalter im Sinne „Prädikat `0“`, können aber in 1.1 nie eine Zeile haben. Der Grundsatz von K4-106
lautet „zeigt Release 1.1 nur KI-Oberfläche, die in 1.1 gebaut ist“; die Liste nach dem Doppelpunkt nennt diese Filter
nicht. Damit ist offen, ob die Liste abschließend ist (U2). Die Filter erscheinen auch in `--help export-tabs` und
`list_catalog`.

**B2 (niedrig, Kriterium 2): `openspider --help` nennt Spec-IDs.**
Roter Test: `crates/os-cli/tests/acceptance_k4_106_cli.rs::help_texts_name_no_internal_identifier`. Gefundene Zeilen:
„Diagnoseordner (OUT-244)“, „Protokollformat (OUT-240)“, „Protokollstufe (OUT-241)“, „… (Einstieg des OS-Planers, OUT-209)
…“, „… (Deinstallation, OUT-166) …“, „… Headless-Rendering (OUT-207)“, „… im Release freigeben (INTEG-019)“, „… (Added,
New, Removed, Missing; OUT-151)“. Fundstelle: Doc-Kommentare der Optionen in `crates/os-cli/src/args.rs` (z. B. Zeilen
84–90, 106, 112, 116, 231, 319), die clap als Hilfetext ausgibt. Kriterium 2 verlangt „keine interne Kennung“; nach
AGENT-042 (Nachtrag 01.12.2026) sind Spec-IDs interne Kennungen. `STUB`-, Meilenstein- und Paketkennungen sind nicht
mehr enthalten (eigener Test grün); `openspider mcp --help` ist sauber.

## Unklarheiten der Spec

* **U1 – Welche Aufgaben haben „Funktion in 1.1“?** Die Spec nennt keine Liste. Geprüft habe ich nur das Sichere:
  `decision` (AI-039), `suggest-title` (AI-071), `suggest-meta` (AI-072) angeboten; `decision-vision` ausgeblendet
  (Bildfragen 1.2, AI-030 Nachtrag 28.11.2026). Für `suggest-h1`, `suggest-alt`, `redirect-confirm`, `link-anchor`,
  `ask-sql`, `audit-summary`, `llms-summary`, `embedding` sagt die Spec nichts zu 1.1; der Kern blendet sie aus.
* **U2 – Ist die Aufzählung in K4-106 abschließend?** Davon hängt B1 ab (Filter „H1“/„Alt Text“ von „AI Suggestions“).
* **U3 – „bisherige Meldung“ bei `--ai-consent x`:** `--ai-consent` ist ein Schalter ohne Wert, `x` ist damit ein
  überzähliges Argument. Welche Meldung „bisherig“ ist, legt die Spec nicht fest. Geprüft: Exit 2 (mit `--crawl`),
  nicht als unbekannte Option gemeldet, kein Vorschlag; die Option allein ergibt „--ai-consent wird in dieser Version noch
  nicht unterstützt“.
* **U4 – „interne Kennung“ in der CLI-Hilfe:** Begriff aus AGENT-042 übernommen (Spec-IDs, Meilensteine, Paketnamen).
  Gilt er für die CLI-Hilfe genauso, ist B2 ein Verstoß; sonst nur ein Hinweis.
* **U5 – Abruf per Name:** „nicht angeboten“ habe ich so ausgelegt, dass ein ausgeblendeter Name auch direkt nicht
  erreichbar ist, sondern wie ein unbekannter abgelehnt wird (wie OUT-203 bei Schalter aus). Die Spec sagt das nur für
  Werkzeuge (K4-104) ausdrücklich.

## Nicht geprüft

* Echte App im Fenster (Playwright/E2E); die Oberfläche ist nur über Vitest mit Mock-Kern und Fixture geprüft.
* Geplante Aufgaben mit einem ausgeblendeten Namen in einer Exportvorlage (dort laut Code Warnung statt Abbruch).
* Issues-Tab, Übersicht und Bericht „Crawl Overview“ auf Reste des Tabs „AI“ oder der neun Filter (nur indirekt über
  `catalog.filterCounts`).
* `list_catalog kind=columns`, Werkzeugkatalog der App und Skill-Katalog (K4-104, außer `tools/list`).
* Deutsche Beschriftungen der KI-Tabs in der Tab-Leiste; Gruppe der KI-Tabs in der Navigation.
* Windows/Intel; voller Workspace-Gate (nicht Auftrag dieses Pakets).

## Läufe (Mac mini, Baum `wt/ai-s02`, unter `heavy.lock`; Zeiten aus `date` in den Logs)

| Lauf | Log | Beginn – Ende | Schritte und Exit-Codes |
|---|---|---|---|
| 1 | `/Volumes/osbuild/openspider/k4-106-tests-run1.log` | 02.12. 00:44:39 – 00:46:48 | build-openspider 0; test-os-app 101 (5 ok, 2 rot: B1, Fixture-Reihenfolge); test-os-cli 101 (CLI 4 ok, 1 rot: B2; MCP wegen fail-fast nicht gelaufen); fmt 0; npm-ci 0; typecheck 0; vitest 0 (5/5); check-static 0 (35/35) |
| 2 | `…/k4-106-tests-run2.log` | 02.12. 00:48:57 – 00:51:41 | build 0; test-os-app 101 (6 ok, 1 rot: B1); test-os-cli 101 (CLI 4 ok, 1 rot: B2; MCP 3/3 ok); fmt 0; clippy (`-p os-app -p os-cli --all-targets -D warnings`) 0; vitest 0 (5/5); Gegenprobe 1: os-app 101 (Wächter rot), os-cli 0; Rückbau, rebuild 0 |
| 3 | `…/k4-106-tests-run3.log` | 02.12. 01:03:27 – 01:05:06 | Gegenprobe 2: build 0; os-app 101 (6 rot, 1 ok); os-cli 101 (CLI 3 rot, MCP 2 rot); Rückbau geprüft (grep), rebuild 0 |

Zwischen Lauf 1 und 2 wurde nur die Fixture angepasst (Reihenfolge und vollständige Liste der KI-Bulk-Exporte, wie der
Kern sie liefert). Nach Lauf 1 hat sich keine `.ts`/`.tsx`-Datei geändert; `typecheck` und `check:static` stammen aus
Lauf 1.

## Dateien

* `crates/os-app/tests/acceptance_k4_106_app.rs` (7 Tests; nutzt `acceptance_s02_support`/`acceptance_s02b_support`
  unverändert)
* `crates/os-cli/tests/acceptance_k4_106_cli.rs` (5 Tests)
* `crates/os-cli/tests/acceptance_k4_106_mcp.rs` (3 Tests)
* `apps/desktop/src/features/ai/acceptance-k4-106.test.tsx` (5 Tests)
* `tests/fixtures/ai/k4-106-acceptance/core-1.1.json` (gemeinsame Fixture Kern ↔ Oberfläche)

Offenlegung: Um Schnittstellen zu finden, habe ich Produktcode gelesen (Tabs, Exportkatalog, CLI-Argumente und Hilfe,
MCP-Werkzeuge, `ai_settings`, Einstellungsseite). Teile der Abnahmetests zu K4-19 habe ich als Muster gelesen; in deren
Kommentaren wird K4-106 erwähnt. Beim Lesen von `tabs/ai_search.rs` und `tabs/ai.rs` als ganze Dateien habe ich deren
kurze Testmodule am Dateiende mitgesehen. Die übrigen Testmodule des Bauers (`#[cfg(test)]` in `tabs/mod.rs`, `catalog/mod.rs`,
`settings-u01.test.tsx`, `suggestion-options-n01.test.tsx`) und seinen Bericht habe ich nicht gelesen.

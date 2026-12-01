# M4-D02a „Decision-Ergebnisse“ – unabhängige Abnahme

Zweig `ai/d02a-tests` (von `ai/d02a`, Kopf ff46deab; nach Eingang von „D02a-N1“ e23eb896 und der berichtigten Spec
8f19d43a per Merge aktualisiert). Geprüft nur aus `docs/spec/08-ai.md` (AI-020, AI-031, AI-036 … AI-039 mit Nachtrag
K4-101 in der berichtigten Fassung vom 01.12.2026, AI-121), `05-ui.md` UI-004 (K4-89) und `06-output-ops.md` OUT-203.
Bericht und Tests des Bauers wurden nicht gelesen. Nur ai-mock, keine echten Anbieter, kein Schlüsselbund.

**Urteil: nicht abgenommen** – drei Ausgabewege zeigen bei ausgeschaltetem Schalter „KI (Vorschau)“ weiterhin
KI-Spalten (B-1 … B-3, verstoßen gegen das ausdrückliche Kriterium von K4-89/K4-101 „keine KI-Spalte auf allen
Ausgabewegen“). Alles Übrige im Kern (Tab, Spalten, Schwellwerte, Filter, Statuswerte, Versionen, Langformat, N1 im Raster
der App) ist grün.

## Tests

| Datei | Ebene |
|---|---|
| `tests/fixtures/ai/d02a-acceptance/states.rs` | Fixture: Crawl-Datei mit 17 URLs (Host `d2a.test`), Fragen predicate/choice/score, zwei Versionen einer Frage, eine nicht mehr aktive Frage, Systemfrage `soft-404`, alle Statuswerte |
| `crates/os-analyze/tests/acceptance_d02a_tab.rs` | Kern: Tab, Internal, Filter, Zähler (15 Tests) |
| `crates/os-export/tests/acceptance_d02a_export.rs` | Langformat und Tab-Export (6 Tests) |
| `crates/os-app/tests/acceptance_d02a_app.rs` | App über Commands, In-App-MCP, CLI im Prozess, Vergleich; echter Crawl der Fixture-Site + `ai.decisionsRun` gegen ai-mock (4 Tests) |
| `apps/desktop/src/features/ai/decisions/acceptance-d02a-panel.test.tsx` | Vitest: Bereich neben der Tabelle (6 Tests) |

## Kriterium → Test → Ergebnis

| Kriterium | Test | Ergebnis |
|---|---|---|
| AI-039 eine Zeile je URL aus G, Basisspalten, `Skipped (scope)` mit leeren Wertespalten | `one_row_per_url_of_g_with_base_columns_and_skipped_scope` | ok |
| AI-036 genau die Spalten des Typs (+ `<Q> Refusal Reason`, AI-038); deaktivierte Frage ohne Spalten (Tab und Internal) | `exactly_the_columns_of_each_type_and_none_for_inactive_questions` | ok |
| AI-036 `<Q> Version` nicht in der Ansicht | `version_column_is_not_shown_in_the_view` | ok |
| AI-036 `<Q> Version` im Export (Tab-Export mit Standardspalten) | `tab_export_contains_the_version_column` | **rot → B-5** |
| AI-036/AI-020/AI-038 Wertespalten leer bei Status ≠ Success, Status unverändert, Refusal Reason, Source/Model | `value_columns_are_empty_unless_success_and_status_is_shown_verbatim` | ok |
| AI-036 `<Q> Probabilities` kompaktes JSON in Definitionsreihenfolge (gespeichert abweichend) | `probabilities_json_follows_the_definition_order` | ok |
| AI-036 numerische Sortierung; `false` < `true` < leer | `numeric_and_predicate_sort_order` | ok |
| AI-036 Internal = AI Decisions je URL | `internal_and_ai_decisions_show_identical_values` | ok |
| AI-037 Grenzen (0,5/0,4999; Band 0,35 und 0,6499 drin, 0,65 nicht; Low Confidence 0,6/0,5999; Below 1,49/1,5; Level-Labels), Filterzähler rechte Übersicht, `Errors` (inkl. `Error: Output limit reached`, `Budget exceeded`, `Quota exceeded`; ohne Refusal/Skipped), `Refusals`, `Pending`, `Self-reported Probabilities` | `filters_at_the_boundaries_with_default_thresholds` | ok |
| K4-72 Profil vor Definition vor Standard, je Feld; Zähler folgen ohne Lauf | `profile_thresholds_win_over_definition_and_default_per_field` | ok |
| K4-72 Profilwerte genau auf gespeicherten Werten | `profile_thresholds_exactly_at_stored_values` | ok |
| K4-72 Systemfrage `soft-404`, `true_at` 0,05 → 0,08 wird `true` | `profile_threshold_of_a_system_question` | ok |
| AI-037 ungültige Schwellwerte (außerhalb 0–1, von > bis) → Feldfehler (Profil) | `invalid_profile_thresholds_are_rejected_with_a_field_error` | **rot → B-6 / U-1** |
| AI-037 Oberfläche: gültiger Wert wird je Frage-id gespeichert | Vitest „gültiger Schwellwert …“ | ok |
| AI-037 Oberfläche: 1,5 bzw. Band 0,8 > 0,65 → nicht speichern, Feldfehler | Vitest (2 Tests) | **rot → B-6 / U-1** |
| AI-037/K4-72 in der App: `config.set` ändert Zähler `AI Soft 404: True`, Mock-Zähler unverändert | `threshold_change_updates_filter_counts_without_request` | ok |
| AI-031 zwei Versionen: aktuelle gilt, ältere Ergebnisse bleiben sichtbar; je URL eine Zeile (Tab, Internal) | `two_versions_in_one_file_tab_and_internal` | ok |
| AI-031 zwei Versionen im Langformat | `long_format_with_two_versions_of_a_question` | ok |
| AI-031 Hinweis „Frage aktualisiert (1.0.0 → 2.0.0) – neu analysieren?“ / kein Hinweis bei aktueller Version | Vitest (2 Tests) | ok |
| AI-039 Langformat: Kopfzeile, |G| × aktive Fragen, je Paar 1 Zeile, Skipped-Zeilen leer, nicht aktive Frage fehlt | `long_format_header_and_one_row_per_pair` | ok |
| AI-039 Zellformate: Dezimalpunkt, ≥ 4 Stellen ungerundet, `true`/`false` nach `true_at` | `long_format_numbers_and_predicate_values` | ok |
| AI-039/AI-020 Statuswerte unverändert, leere Zellen statt `null`/`0` | `long_format_statuses_and_empty_cells` | ok |
| K4-72 Langformat folgt dem Profil | `long_format_follows_profile_thresholds` | ok |
| AI-039 App = CLI (nach BOM/Zeilenende), 25 × 2 Zeilen, Skipped 3 + 2 | `long_format_app_and_cli_are_identical` | ok |
| K4-101 (berichtigt): Schalter an, keine aktive Frage → Tab da, keine Fragenspalten, URL-Liste; nach Aktivieren Spalten | `tab_exists_without_active_questions_and_gains_columns_on_activation` (Kern), `k4_101_tab_without_active_questions_then_after_activation` (App) | ok |
| K4-101 Hinweis neben der Tabelle de/en | Vitest „ohne aktive Fragen …“ | ok |
| K4-89 `tabs::without_ai` entfernt Tab und alle KI-Spalten von Internal | `without_ai_removes_the_tab_and_every_ai_column_of_internal` | ok |
| K4-89/K4-101 je Ausgabeweg (App-Datei aus Lauf bei Schalter an) | `switch_off_hides_ai_decisions_on_every_output_path` | **rot → B-1 … B-4** |

Einzelergebnis der Ausgabewege bei Schalter aus (aus dem roten Test, Log Lauf 2/3):

| Weg | Ergebnis |
|---|---|
| Tab-Leiste `catalog.tabs` | ok (kein KI-Tab) |
| Spaltenkatalog `catalog.columns` Internal (N1) | ok |
| Raster Internal mit Katalogspalten (N1) | ok |
| Raster mit gespeicherter Spaltenauswahl + Sortierung auf `AI Page Type` (N1) | ok, kein Fehler, keine KI-Spalte |
| Export der Ansicht `export.view` mit `allColumns: true` | **B-2** |
| `export.multi` („Internal:All“, „Crawl Overview“) | ok |
| `export.bulk` „AI Decisions:All Answers“ | **B-4** (angenommen, Datei mit KI-Ergebnissen) |
| MCP `query_urls` Internal, `columns: "all"` | **B-1** |
| MCP `url_details`, `list_catalog`; `query_urls` „AI Decisions“ → Fehler | ok |
| CLI `--export-tabs "Internal:All"` | **B-3** |
| CLI `--save-report "Crawl Overview"`; `--bulk-export "AI Decisions: All Answers"` → Exit 2 | ok |
| Vergleich: `catalog.columns` Internal und `sidebar.overview` | ok |
| Gegenprobe Schalter wieder an → Spalten zurück | ok |

## Befunde

**B-1 MCP `query_urls` liefert KI-Spalten bei Schalter aus.** Test `switch_off_hides_ai_decisions_on_every_output_path`.
Erwartet (UI-004 K4-89: MCP-Werkzeuge inkl. `query_urls`; AI-039 K4-101 „keine KI-Spalte auf allen Ausgabewegen“): keine
Spalte `AI Page Type …`/`AI Soft 404 …`. Tatsächlich: `query_urls` Internal mit `columns: "all"` liefert alle 15
Fragenspalten (`AI Page Type`, `… Confidence`, `… Probabilities`, `… Status`, `… Source`, `… Model`, `… Refusal Reason`,
`… Version`, `AI Soft 404 …`). Ursache nach Lesen: Der Tab wird gegen `tabs::without_ai` aufgelöst, die Abfrage selbst
läuft aber über `views::query_view` mit dem vollen Register. **Blockiert 1.1: ja** (ausdrücklich genannter Weg; ein
Agent sieht KI-Daten, obwohl der Nutzer die KI ausgeschaltet hat).

**B-2 App-Export der Ansicht mit „alle Spalten“ enthält KI-Spalten bei Schalter aus.** `export.view` (Internal,
`allColumns: true`): Kopfzeile mit denselben 15 Fragenspalten. Erwartet: keine (K4-89 „Exporte der App“). Das Raster selbst
ist nach N1 sauber, der Export „Alle Spalten exportieren“ nicht. **Blockiert 1.1: ja** (Nutzerweg im Menü der Tabelle).

**B-3 CLI `--export-tabs "Internal:All"` enthält KI-Spalten bei Schalter aus.** Kopfzeile mit `AI Page Type`,
`AI Page Type Confidence`, `AI Page Type Status`, `AI Soft 404`, `AI Soft 404 Probability`, `AI Soft 404 Status` (die
sichtbaren Standardspalten). Erwartet: keine (K4-89 Kommandozeile). **Blockiert 1.1: ja** (Standardexport der CLI).

**B-4 App `export.bulk` „AI Decisions:All Answers“ wird bei Schalter aus ausgeführt.** Die Datei enthält alle Antworten.
OUT-203 (CLI) und K4-89 verlangen, dass KI-Namen bei Schalter aus unbekannt sind; die CLI lehnt korrekt mit Exit 2 ab,
der Exportkatalog der App blendet den Namen nach Lesen aus (`shows_name`), der Command nimmt ihn trotzdem an.
**Blockiert 1.1: nein** (über die Oberfläche nicht erreichbar, nur Schnittstelle); vor 1.1 wünschenswert.

**B-5 Tab-Export „AI Decisions“ ohne `<Q> Version`.** Test `tab_export_contains_the_version_column`. AI-036 „`<Q> Version`
(nur Export)“, AI-031 „Spalte `<Q> Version` im Export“. Tatsächlich ist die Spalte in der Ansicht ausgeblendet und fehlt
deshalb im Standard-Tab-Export (wie `--export-tabs "AI Decisions:All"`); nur mit „alle Spalten“ wäre sie dabei. Im
Langformat steht `Question Version`. **Blockiert 1.1: nein.** Siehe auch U-3.

**B-6 Ungültige Schwellwerte werden nicht abgelehnt.** (a) Profil: `ai.thresholds.d2a-pred` mit `true_at` 1,5 / −0,1,
Band `[0.7, 0.3]`, `low_confidence_below` 2 → `CrawlConfig::validate` meldet keinen Fehler (Test
`invalid_profile_thresholds_are_rejected_with_a_field_error`). (b) Oberfläche: Eingabe 1,5 wird still auf 1 gekürzt
gespeichert; „unsicher von“ 0,8 bei „bis“ 0,65 wird als `[0.8, 0.65]` gespeichert, ohne Meldung am Feld. Erwartet nach
Auftrag: Feldfehler, nichts gespeichert. **Blockiert 1.1: nein** (Folge ist ein leerer bzw. unsinniger Filter, keine
Datenänderung); die Spec-Grundlage ist dünn, siehe U-1.

**Beobachtungen (kein Befund):**
- Die Zahlfelder der Schwellwerte runden auf 2 Stellen; 0,4999 lässt sich in der Oberfläche nicht eingeben (das Feld zeigt
  „0.50“ und speichert nichts). Die Spec legt die Genauigkeit der Eingabe nicht fest.
- Laut Hinweis des Orchestrators bekommt eine Ansicht ohne Spaltenliste die Standardspalten aus `os-analyze`; nicht
  gesondert geprüft (das Raster der App öffnet mit der Katalogliste und ist sauber).

## Unklarheiten

- **U-1** AI-037 nennt keine Gültigkeitsregel und keinen Feldfehler für Schwellwerte; Maßstab hier: 08 Konventionen
  („Wahrscheinlichkeiten liegen immer in [0, 1]“) und CRAWL-140 („Wertebereiche, min ≤ max“). Ob gekürzt oder abgelehnt
  wird, sollte die Spec festlegen.
- **U-2** Langformat „jedes Paar (URL ∈ G, aktive Seitenfrage)“: Für eine nach dem Crawl aktivierte Frage ohne Einträge
  (ohne Segment-Bereich) entstehen keine Zeilen; ob dann `Pending`-Zeilen erwartet werden, sagt die Spec nicht. Nicht
  geprüft.
- **U-3** Langformat `Probability` bei `choice`/`score` und `Value` bei `score` (Label oder Score) sind nicht festgelegt;
  geprüft nur `Probability` bei predicate, `Score`/`Confidence` bei score, `Value`/`Confidence` bei choice.
  Ebenso offen, ob „`<Q> Version` (nur Export)“ den Standard-Tab-Export meint (B-5).
- **U-4** Basisspalte `Segment` (AI-039) nicht geprüft (Fixture ohne Segmente).
- **U-5** Maßgebliche Zeile, wenn die aktuelle Version `Pending` ist und eine ältere `Success` hat (Neuanalyse läuft):
  nicht festgelegt, nicht geprüft. Ebenso, ob Filter `Pending` auch `Pending (confirmation|consent|batch)` umfasst
  (geprüft nur `Pending`).

## Gegenprobe (Lauf 2, Log `/Volumes/osbuild/openspider/ai-d02a-tests-run2.log`)

Kurzzeitiger Patch auf dem Mini in `crates/os-analyze/src/tabs/ai_decisions.rs` (nicht committet, danach
wiederhergestellt): Filter `True` mit `>` statt `>=`, Profilwert `true_at` ignoriert.
- `filters_at_the_boundaries_with_default_thresholds` → **FAILED** (0,5 nicht mehr `true`).
- `profile_thresholds_win_over_definition_and_default_per_field` → **FAILED**.
- `threshold_change_updates_filter_counts_without_request` (App, echter Lauf) → **FAILED** („true_at 0,0001: alle
  Ergebnisse true“).
Nach Wiederherstellung sind alle drei grün (Lauf 4).

## Läufe (Mini `100.110.232.127`, Baum `wt/ai-s02`, Sperre `heavy.lock`)

| Lauf | Zeit (Log) | Inhalt | Log |
|---|---|---|---|
| 1 | gestartet 04:13, Sperre 06:10:02 – 06:11:36 | fmt, os-analyze (Kompilierfehler im Test), os-export 5/6, os-app 3/4, typecheck 0, Vitest 3/6 | `/Volumes/osbuild/openspider/ai-d02a-tests-run1.log` |
| 2 | 06:16:00 – 06:17:53 | os-analyze 14/15, os-app 3/4 (Einzelbefunde), Vitest 4/6, Gegenprobe, clippy os-analyze+os-export 0 | `/Volumes/osbuild/openspider/ai-d02a-tests-run2.log` |
| 3 | 06:45:52 – 06:46:29 | `cargo fmt --all --check` 0, clippy os-analyze+os-export `--all-targets` 0, clippy os-app (eigenes Testziel) 0, typecheck 0, Vitest 4/6; Rust-Ergebnisse ungültig (veraltete Artefakte der Gegenprobe, rsync setzte alte Zeitstempel) | `/Volumes/osbuild/openspider/ai-d02a-tests-run3.log` |
| 4 | 07:27:11 – 07:28:17 | nach `touch` der wiederhergestellten Datei: os-analyze 14/15, os-export 5/6, os-app 3/4 – rot genau B-1 … B-6 | `/Volumes/osbuild/openspider/ai-d02a-tests-run4.log` |

Sperrzeit zusammen rund 6 Minuten (Wartezeit auf die Sperre vor Lauf 1 knapp 2 h). clippy für os-app nur für das eigene Testziel (`--test acceptance_d02a_app`), nicht
`--all-targets` über alle rund 200 Testziele von os-app (Ressourcenregel des Minis); os-ai hat keine eigenen Tests.

## Nicht geprüft

- Playwright-E2E (Tab-Leiste, Detailbereich mit Balken im echten Fenster): aus Zeit- und Sperrgründen nicht gebaut;
  Tab-Leiste und Raster über die Commands geprüft, Bereich neben der Tabelle in Vitest.
- Detailbereich „KI-Entscheidungen“ (AI-039 Verteilung als Balken): nicht geprüft.
- Hinweis-ID an der Statuszelle `Skipped (input unavailable)` (K4-38): nicht geprüft.
- `sql_query` (MCP): die Spec verlangt dort nichts.
- Außerhalb 1.1 (vom Orchestrator zurückgestellt): 2 Nachkommastellen in der Tabelle, Kosten im Detailbereich, Option „Nur
  Einträge im Geltungsbereich“ in der Oberfläche, Vorschau betroffener URLs samt < 3 s bei 100.000 Zeilen, Filter der
  übersprungenen Einträge, altes Kriterium „ohne aktive Fragen ausgeblendet“. Bildfragen (1.2).

# M4-N01 – Unabhängige Abnahme (Testagent)

Stand: 29.11.2026 · Zweig `ai/n01-tests` auf Bauer-Stand `int/n01` = `dd4a7192` (N01 Teil 1–4 plus `main`) · Testagent Claude
Opus 5.5 (medium)

Grundlage allein `docs/spec/08-ai.md` – AI-012 (Kalibrierung, Rundung), AI-013 (Nachtrag 28.11.2026, K4-60 (a)), AI-014
(Anzeigename „Anfrageprotokoll“/„Request Log“), AI-018 (Nachtrag 26.11.2026, zuletzt fokussiertes Hauptfenster), AI-020 (alle
Nachträge vom 27./28.11.2026 zu Fragen mit Segment-Bereich mit K4-56 und den Ergänzungen (a)–(d), „fertige bleiben
unverändert“, Querverweis Vorschlagslauf), AI-030 (Bildfragen in 1.1, Auslegung (b)), AI-070/AI-075 (Optionen im Profil,
Bereichsprüfung, Regel (2); Schließen während eines Vorschlagslaufs) – sowie `docs/plan/M4-reports/n01-auflagen.md`
(Abschnitte A–G, vor allem F und G), `docs/plan/M4.md` (Abschnitt 2, Abschnitt 7 K4-56 … K4-60) und der Paketeintrag
`M4-N01`. Bauer-Berichte (`n01.md`, `n01-teil3.md`) und Bauer-Tests nicht gelesen. Gelesen wurde nur die öffentliche
Schnittstelle (Commands `ai.decisionsRun`, `ai.costEstimate`, `ai.suggestRun`, `ai.consentStatus`, `segment.*`, `config.*`;
`os_ai::decisions::exec::DecisionRun`, `os_ai::run::{items, RunEnv}`, `os_app::commands::ai_consent::note_main_focus`;
Tabellen der Crawl-Datei). Alle KI-Requests gegen den ai-mock (`os-testsite`), Testschlüssel nur im Arbeitsspeicher bzw. in
`OPENSPIDER_AI_KEY_OPENAI` des Kindprozesses; Schlüsselbund nicht berührt. Bau und Läufe nur auf dem Mac mini unter
`heavy.lock`.

## Dateien

| Datei | Inhalt |
|---|---|
| `crates/os-app/tests/acceptance_n01_app.rs` | 11 Tests: Segment-Fragen (E19, K4-56, (a), (b), (c) 3, (d), Ausnahme „ausstehende Bedingungen“), Bildfragen (E17 (b)), Voranschlag ±25 %/±5 % (AI-012), Vorschlagsoptionen (K4-35, App und Profilprüfung gegen `tests/fixtures/config/default.osconfig`), Datenflussübersicht (AI-018) |
| `crates/os-app/tests/acceptance_n01_budget.rs` | 3 Tests: K4-60 (a) über `DecisionRun` – Budget im Lauf erreicht, Budget 0, Cache-Treffer bei erreichtem Budget |
| `crates/os-app/tests/acceptance_n01_suggest.rs` | 1 Test: Schließen und Ersetzen der Crawl-Datei während eines Vorschlagslaufs (AI-070, Nachtrag 28.11.2026) |
| `crates/os-cli/tests/acceptance_n01_cli.rs` | 2 Tests: Warnzeile der CLI für Fragen mit Segment-Bereich, `--quiet`, Schalter aus (AI-020, (c) 7) |
| `apps/desktop/src/features/export/acceptance-n01.test.tsx` | 2 vitest-Tests: kanonischer Name `AI:Request Log` im Kernkatalog, Anzeigename de/en (AI-014) |

Mitbenutzt (unverändert): `crates/os-app/tests/acceptance_d05_support/mod.rs` (App, ai-mock mit `hold`/`release`,
Fixture-Site), `crates/os-cli/tests/common/mod.rs`. Fixtures: `tests/fixtures/ai/site/` (Host `ai.test`, |G| = 25, |S| = 22),
`tests/fixtures/ai/suggest/pages.json` (zur Laufzeit als Routen ausgeliefert, Startseite `noindex`),
`tests/fixtures/ai/mock-answers.d/v01.json`, `tests/fixtures/config/default.osconfig`. **Keine neue Fixture-Datei.**

## Ergebnis je Kriterium

| Kriterium | Test | Ergebnis | Spec-Stelle |
|---|---|---|---|
| Frage mit Segment-Bereich: während des Crawls (automatische Ausführung) keine Einträge, kein `Skipped (segment)`, kein Request; die andere Frage wie bisher (22 Success, 3 Skipped (scope)) | `app::e19_segment_question_has_no_entries_during_the_crawl_and_runs_after_it` | grün | AI-020 Nachtrag 28.11. (N01 E19), Kriterium 2; AI-030 Nachtrag (E19) |
| „KI-Analyse starten“ danach: Einträge für alle URLs aus G, im Segment gesendet, außerhalb `Skipped (segment)` bzw. `Skipped (scope)`; `notices` leer | dto. | grün | AI-020 E19, (d) |
| Voranschlag vor diesem Lauf zählt die Einträge, die der Lauf sendet | dto. (letztes Assert) | **rot** (Befund A1: 0 statt 5 Einträge) | AI-020 (b) „Voranschlag und Lauf verwenden dieselbe Zuordnung“, (c) 5; AI-012 |
| K4-56 (b): Regel „/products/“ → „/guides/“ (`segment.save`), neuer Lauf sendet nur die neu offenen Einträge; `Success` der URL, die das Segment verlassen hat, und `Skipped (scope)` bleiben unverändert; Voranschlag zählt die neu offenen Einträge (3) | `app::k4_56_new_run_reevaluates_skipped_segment_and_keeps_finished_entries` | grün | AI-020 „Wiederholte Läufe“, Kriterium dort; (c) 5; Teil 3b |
| (b) Regel über das Profil (`config.set`) geändert, direkt danach Voranschlag und Lauf: Lauf sendet nach der neuen Regel, Einträge nach AI-030, die Regel der Datei bleibt die neue | `app::e19_b_stale_assignment_is_refreshed_before_estimate_and_run` | grün bis auf das letzte Assert | AI-020 (b), Kriterium 2 |
| (b) … Voranschlag und Lauf zählen dieselben Einträge | dto. (letztes Assert) | **rot** (Befund A1: Voranschlag 0, Lauf 3) | AI-020 (b), Kriterium 2 |
| (c) 3: `scope.segment = "Shop"`, Segment „shop“ → keine URL gesendet | `app::e19_c3_segment_name_is_compared_exactly` | grün | AI-020 (c) 3, Kriterium 3 |
| Ausnahme: Segment mit Bedingung auf `Link Score`, Analyse nicht abgeschlossen → keine Einträge, kein Request, Meldung der Frage in `notices` mit dem Hinweis | `app::e19_pending_conditions_hold_the_question_back_until_the_analysis_is_complete` | grün (Frage, kein Eintrag, kein Request, Hinweis enthalten) | AI-020 Ausnahme, Kriterium 3 (E19), Kriterium 4 ((d)) |
| … nach abgeschlossener Analyse erneut → Einträge für alle URLs aus G, gesendet = Einträge im Segment | dto. | grün | dto. |
| … Text der Meldung = Hinweis (de/en), Frage und Text getrennt | dto. (letzte Asserts) | **rot** (Befund B1: Text mit vorangestellter Frage-ID) | AI-020 „Hinweis“, (d) |
| (a) Lauf in der Crawl-Pause: Einträge für die gecrawlten URLs nach AI-030, `notices` leer, gecrawlte URLs unverändert, `Paused` | `app::e19_a_run_in_the_crawl_pause_counts_as_a_run_after_the_crawl` | grün | AI-020 (a), Kriterium 1 |
| CLI: Warnzeile auf stderr mit der Kennung, Frage ohne Einträge, Exit-Code und Einträge der übrigen Frage wie ohne die Frage; `--quiet` unterdrückt; Schalter aus → keine Zeile | `cli::e19_cli_crawl_warns_about_segment_questions_and_leaves_them_without_entries`, `cli::e19_cli_without_preview_switch_behaves_like_1_0` | grün | AI-020 E19 Kriterium 4, (c) 7 |
| Bildfrage im Profil: Crawl mit automatischer Ausführung → nur Seitenfrage, keine Zeile in `ai_answers`, kein Bild-Request; der Lauf meldet die Bildfrage | `app::e17_b_image_question_in_the_profile_is_active_in_no_run` | grün (Meldung mit Hinweis enthalten) | AI-030 Nachtrag (E17), Auslegung (b), Kriterium (b) |
| … nur Bildfrage aktiv → Start meldet den Hinweis, kein Request, keine Einträge | dto. | grün | dto. |
| … Text der Meldung = Hinweis (de/en) | dto. (letzte Asserts) | **rot** (Befund B1) | AI-030 (a)/(b), AI-020 (d) |
| Voranschlag unkalibriert: `Items = 22`, `calibrated = false`, ±25 % zu den Ist-Kosten der 22 Requests, niedrig/hoch × 0,75/× 1,25 kaufmännisch gerundet | `app::ai_012_estimate_is_within_25_then_5_percent_of_the_logged_cost` | grün | AI-012 Kriterien 1, 3; Nachtrag 26.11. (Rundung) |
| Nach 22 Protokollzeilen: `calibrated = true`, ±5 %, niedrig/hoch × 0,9/× 1,1 | dto. | grün | AI-012 Kriterium 1, 3 (G8) |
| K4-60: Crawl-Budget 0,004 USD, A bezahlt (0,004 USD je Request), B auf Ollama → 1 bezahlter Request, 21 × `Budget exceeded` für A, alle Einträge von B gesendet | `budget::k4_60_budget_reached_in_the_run_stops_only_paid_entries` | grün (B gesendet; Endstatus von B siehe „Nicht geprüft“) | AI-013 Nachtrag K4-60, Kriterium 1 |
| K4-60: Budget 0 → 0 bezahlte Requests, A `Budget exceeded`, B gesendet | `budget::k4_60_budget_zero_runs_free_entries_only` | grün | AI-013 Kriterium „Bei Budget 0 …“ mit Präzisierung |
| K4-60: Cache-Treffer bei erreichtem Budget → `Success (cached)` ohne Request, B gesendet | `budget::k4_60_cache_hits_run_when_the_budget_is_reached` | grün | AI-013 K4-60, Kriterium 2 (Teil Cache), AI-015 |
| K4-35: Kandidatenzahl 6 bzw. 0, Reparaturrunden 4, Regel (2) aus → Speicherfehler mit Feldangabe, Profil unverändert; 2/0/Regel (5) aus gespeichert; Grenzen 1/3 und 5/0 gültig | `app::k4_35_suggestion_options_are_range_checked_when_saving` | grün | AI-070 Nachtrag K4-35, Kriterien 1 und 2 (App-Teil ohne Oberfläche) |
| Profilprüfung meldet je Option das Feld (Fixture-Profil) | `app::k4_35_profile_validation_reports_the_field_of_each_out_of_range_option` | grün | dto., G2 |
| Schließen während eines Vorschlagslaufs (Request 2 gehalten): kein `busy`, ohne Warten; danach Eintrag 1 mit Kandidaten und `Provisional = 1`, Eintrag 2 ohne Kandidaten und ohne Protokollzeile, keine offene Reservierung; Ersetzen der Sitzung (anderen Crawl öffnen) ebenso, Lauf abgebrochen | `suggest::closing_or_replacing_the_crawl_file_aborts_a_suggestion_run_without_busy` | grün | AI-070 Nachtrag 28.11. (Blocker 5), AI-020 Querverweis |
| Datenflussübersicht im Einstellungsfenster zeigt die Aufgaben des zuletzt fokussierten Hauptfensters; nach Fokuswechsel die des anderen; Einstellungsfenster zählt nicht | `app::ai_018_data_flow_overview_shows_the_last_focused_main_window` | grün (Kern; Fokusmeldung der Tauri-Hülle siehe „Nicht geprüft“) | AI-018 Nachtrag 26.11.2026 |
| `AI:Request Log` ist der kanonische Name im Kernkatalog; Anzeige de „…Anfrageprotokoll“ im Bereich KI, en „…Request Log“ | `vitest: acceptance-n01.test.tsx` (2 Tests) | grün | AI-014 Nachtrag 28.11.2026 (Name, Anzeigename) |

## Befunde

### A – Abweichungen von der Spec

**A1 (mittel) – Der Voranschlag (`ai.costEstimate`) zählt Einträge einer Frage mit Segment-Bereich nicht, solange die Frage
noch keine Einträge hat.** Der Lauf sendet sie trotzdem.

- Reproduktion 1: `app::e19_segment_question_has_no_entries_during_the_crawl_and_runs_after_it` – Crawl der Fixture-Site mit
  automatischer Ausführung, Frage ohne und Frage mit Segment-Bereich („Produkte“ = Adresse enthält `/products/`); nach dem
  Crawl `ai.costEstimate` ohne Argumente → `sections[0].rows = []` (0 Einträge); der anschließende Lauf sendet 5 Requests.
- Reproduktion 2: `app::e19_b_stale_assignment_is_refreshed_before_estimate_and_run` – Crawl ohne automatische Ausführung,
  Regel über `config.set` geändert, `ai.costEstimate` → 0 Einträge; der Lauf sendet 3.
- Gegenprobe: In `app::k4_56_…` (die Frage hat aus einem früheren Lauf Einträge `Skipped (segment)`) zählt der Voranschlag
  richtig (3). Die Abweichung betrifft also den ersten Lauf nach dem Crawl – genau den Fall, den 08 für Segment-Fragen vorsieht.
- Spec: AI-020, Ergänzung (b) „Voranschlag (AI-012) und Lauf verwenden dieselbe Zuordnung“, Kriterium „… Voranschlag und Lauf
  zählen dieselben Einträge“, (c) 5 „Der Kostenvoranschlag eines neuen Laufs zählt die Einträge, die der Lauf neu öffnen
  würde“; AI-012 „Anzahl Einträge im Geltungsbereich“. Auflage G1 nennt die Neuzuordnung ausdrücklich „vor dem Start eines
  KI-Laufs (und des Voranschlags)“.
- Folge: Der Dialog „Kostenvoranschlag“ zeigt für den ersten Lauf einer Segment-Frage 0 Einträge und 0 USD; die
  Bestätigungsregel (AI-012, Schwelle bzw. 50 % des Restbudgets) bewertet über `ai.costEstimate` einen zu niedrigen Betrag.
  Das Budget (Reservierung vor jedem Request) bleibt als Schutz wirksam; daher „mittel“, nicht „hoch“.

### B – Abweichungen mit geringer Wirkung

**B1 (niedrig) – Text der Meldungen in `notices` trägt die Frage-ID als Präfix.** `de`/`en` lauten
`"n01-pending: Fragen mit Segment-Bereich laufen erst nach dem Crawl (KI-Analyse starten)."` bzw.
`"n01-image: Bildfragen werden in dieser Version nicht unterstützt"`; die Frage steht zusätzlich in `question`.

- Reproduktion: `app::e19_pending_conditions_…` und `app::e17_b_image_question_…` (letzte Asserts).
- Spec: AI-020 (d) „je Meldung die Frage und der Text de/en“; der Text ist der Hinweis aus AI-020 („Hinweis“, wörtlich
  festgelegt) bzw. aus AI-030 (a)/(b) („mit demselben Hinweis“). Zeigt D02a/D06 `question` und Text nebeneinander, steht die
  ID doppelt. Alle übrigen Aussagen dieser beiden Tests (keine Einträge, kein Request, Hinweis enthalten, Frage benannt,
  Verhalten nach der Analyse) sind grün.

### Hinweise

- H1: Wird ein Assert verletzt, während der ai-mock einen Request hält, wartet das Verwerfen der App auf den laufenden Lauf
  (die Freigabe im `Drop` des Mocks kommt erst danach). Mein Vorschlagstest gibt deshalb über einen eigenen Wächter frei, der
  vor der App verworfen wird. Kein Befund am Produkt, aber ein Stolperstein für weitere Tests mit `acceptance_d05_support`.
- H2: `node_modules` im Mini-Baum sind APFS-Klone (`cp -c`) des Baums `wt/ai-n01` (gleicher `package-lock.json`) statt
  `npm ci`; das `target` ebenso als Klon angelegt (nur Wiederverwendung der Abhängigkeiten).

## Unklarheiten der Spec

- U1: AI-020 (d) nennt als Beispiel einer Meldung „Frage mit Segment-Bereich in diesem Lauf zurückgehalten“, die Ausnahme und
  die Kriterien verlangen „die Meldung mit dem Hinweis“ (wörtlicher Text „Fragen mit Segment-Bereich laufen erst nach dem
  Crawl (KI-Analyse starten).“). Der Bau nimmt den Hinweis (mit ID-Präfix, B1); ich prüfe gegen den Hinweis. Inhaltlich passt
  „laufen erst nach dem Crawl“ schlecht zu einem Lauf, der bereits nach dem Crawl startet und nur auf die Analyse wartet –
  Bitte um Klarstellung, welcher Text gemeint ist.
- U2: AI-013 K4-60 Kriterium 1 verlangt für die Ollama-Einträge `Success`. Der ai-mock hat für den Ersatzweg der
  Decision-Fragen (strukturierte Ausgabe über Ollama) keine schemagerechten Antworten (Antwortbuch: `default` = `{"ok":true}`);
  ein `Success` ist damit gegen den Mock nicht erreichbar. Geprüft ist, dass alle Einträge von B gesendet werden und weder
  `Budget exceeded` noch `Pending` tragen. Für die volle Prüfung bräuchte es Mock-Antworten für den Ersatzweg (Fixture-Paket
  T01 bzw. Planer).

## Nicht geprüft

- AI-032 Nachtrag 28.11.2026 (E18, F1): Seitentext im Rendering-Modus aus dem gerenderten DOM bzw. abgeleitet aus dem
  gespeicherten gerenderten DOM – braucht einen Crawl im Rendering-Modus (Chromium); nicht in diesem Lauf.
- AI-013 K4-60 Kriterium 2 (Sperre nach `over_reservation = true`): Der Decisions-Mock liefert keine Antwort über der
  Reservierung (nur OpenRouter `cost-mismatch`); nicht gebaut. Kriterium 3 (OpenRouter-Modell mit Preis 0) nicht gebaut; der
  gleichwertige Fall „Reservierung 0“ ist über Ollama geprüft.
- AI-018 Auflage G3: Fokusmeldung der Tauri-Hülle (`WindowEvent::Focused(true)` → `note_main_focus`) – nur in der Hülle
  prüfbar; geprüft ist die Wirkung von `note_main_focus` im Kern.
- AI-014: Exportdialog mit der Zeile „Anfrageprotokoll“ (Oberfläche) und Gleichheit mit `--bulk-export "AI:Request Log"`; geprüft
  sind Katalogname und Übersetzung.
- AI-070 K4-35 Oberfläche (Schalter von Regel (2) sichtbar und nicht bedienbar, Eingabefehler am Feld) – Paket der
  Konfigurationsseite; geprüft ist die Prüfung beim Speichern (`config.set`, `validate`).
- AI-020 „Fortsetzen sendet jeden Eintrag genau einmal“ und Pause/Stopp/Absturz – abgedeckt durch die Abnahme D05
  (`acceptance_d05_*`), nicht erneut gebaut.
- AI-030 Auslegung (a) (Import einer Bildfrage im Bibliotheksdialog) – Paket M4-D06.

## Fremde Dateien

| Datei | Änderung |
|---|---|
| – | keine (nur neue Testdateien und dieser Bericht) |

## Zahlen

Abschlussläufe auf dem Mac mini (`wt/ai-n01-tests`, Stand `dd4a7192` + Testcommits, unter `heavy.lock`):

| Lauf | Ergebnis |
|---|---|
| `cargo test -p os-app --test acceptance_n01_app --locked` | 11 Tests: 7 grün, **4 rot** (A1 zweimal, B1 zweimal), 5,7 s |
| `cargo test -p os-app --test acceptance_n01_budget --locked` | 3 grün, 0,9 s |
| `cargo test -p os-app --test acceptance_n01_suggest --locked` | 1 grün, 1,5 s |
| `cargo test -p os-cli --test acceptance_n01_cli --locked` | 2 grün, 7,9 s |
| `cargo fmt --all --check` | grün |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | grün |
| `npm run -w apps/desktop typecheck` | grün |
| `npm run -w apps/desktop test` | 180 Dateien, 1 445 Tests grün, 2 übersprungen (darunter `acceptance-n01.test.tsx`, 2 Tests) |

Den vollen `cargo test --workspace` habe ich nicht laufen lassen (Auftrag: macht die CI). Die vier roten Tests sind über drei
Läufe hinweg gleich rot (kein Wackler).

## Ergebnis

Abnahme mit Befunden: A1 (mittel, Voranschlag zählt Segment-Fragen ohne Einträge nicht), B1 (niedrig, Text der `notices` mit
ID-Präfix). Kein Befund der Schwere „hoch“; vier rote Tests.

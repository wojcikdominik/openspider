# M4-D02b – unabhängige Abnahme (Laufsteuerung in der Oberfläche)

Testagent ohne Bauer-Kontext (Bericht `d02b.md` und Tests des Bauers nicht gelesen). Stand: Zweig `ai/d02b-tests`, abgezweigt
von `ai/d02b` (3ee3f8cc). Soll ausschließlich aus `docs/spec/08-ai.md` (AI-010 K4-100, AI-012, AI-013, AI-015, AI-017, AI-020,
AI-031, AI-038, AI-039, AI-071 mit Nachträgen), `docs/spec/05-ui.md` UI-004 und den Auflagen E14 (1) – (5)/E16
(`n01-auflagen.md`). Nur gegen ai-mock, nur erfundene Schlüssel (`sk-TEST-…`).

**Urteil: abgenommen mit Befunden.** Die Auswahl der Einträge ist für alle Aktionen exakt (Kern und `ai.decisionsRun`,
Matrix unten vollständig Soll = Ist), Sperren, Stoppen, Bestätigung während des Crawls, Rate-Limit-Hinweis, Kontextmenü und
Schalter aus verhalten sich wie spezifiziert. Fünf Befunde, keiner blockiert 1.1 aus Nutzersicht.

## Tests (neue Dateien)

| Datei | Inhalt |
|---|---|
| `crates/os-ai/tests/acceptance_d02b_core.rs` | Kern: Matrix je Auswahl, Voranschlag = Lauf, Cache nur für Refusals umgangen, K4-100, Pausen im Register (11 Tests) |
| `crates/os-app/tests/acceptance_d02b_app.rs` | App über Commands: Matrix je Aktion über `ai.decisionsRun` + `ai.costEstimate`, Budgetende echt, Neu analysieren, Stoppen, Bestätigung, Sperren, Schalter aus, `ai.runStatus` (17 Tests) |
| `crates/os-app/tests/acceptance_d02b_suggest.rs` | Stopp-Kriterium AI-071 (K4-32) über `crawl.stop` ohne Engine (1 Test) |
| `apps/desktop/src/features/ai/decisions/run/acceptance-d02b.test.tsx` | Leiste, Hinweise de/en, Aktionen → Auswahl, Kontextmenü, E14 (1)/(2), Schalter aus, Rate-Limit-Hinweis (17 Tests) |
| `apps/desktop/e2e/acceptance/d02b-run.spec.ts` | E16: Bridge, Starten gesperrt/aktiv, Abbrechen/Starten im Voranschlag, Stoppen; Kontextmenü mit/ohne Schalter (2 Tests) |

## Kriterium → Test → Ergebnis

| Kriterium | Test(s) | Ergebnis |
|---|---|---|
| AI-039/AI-020: „KI-Analyse starten“ sendet nur offene/wartende Einträge, K4-100 | core `matrix_start_sends_only_open_entries`; app `matrix_start` (Auswahlteil) | ok |
| AI-020: „Fehlgeschlagene erneut anfragen“ nur `Error: …`, `Quota exceeded`, `Budget exceeded` | core `matrix_retry_failed_…`; app `matrix_retry_failed` | ok |
| AI-013: „Budget erhöhen und fortsetzen“ nur `Budget exceeded` | core `matrix_raise_budget_…`; app `matrix_raise_budget`, `raise_budget_and_continue_after_a_real_budget_end` | ok |
| AI-015: „Refusals erneut versuchen“ umgeht den Cache nur für Refusals | core `matrix_retry_refusals_…`, `refusal_retry_does_not_disable_the_cache_for_successes`; app `matrix_retry_refusals` | ok |
| AI-038: mit anderem Modell nur Refusals, an das gewählte Modell, neuer Weg | app `matrix_retry_refusals_with_another_model`; vitest Kontextmenü/Modelldialog | ok (Einschränkung U4) |
| AI-012: Voranschlag = Lauf (Einträge, Requests) | core `estimate_equals_run_for_*` (4); app `matrix_*`, `raise_budget_…`, `stop_…`, `reanalyse_…` | ok außer **B1**, **B5** |
| AI-010 K4-100 | core `k4_100_price_unknown_is_reopened_once_a_price_is_known`; app `matrix_start` | ok |
| AI-031 / E14 (4): Neu analysieren, `Skipped (input unavailable)` nicht ohne Feld gesendet | app `reanalyse_after_a_new_version_skips_unavailable_inputs` | Lauf ok; Voranschlag **B5** |
| E14 (2)/AI-020: Stoppen, während nur noch die KI-Warteschlange läuft; nichts verloren, Fortsetzen ohne Fertige | app `stop_while_only_the_ai_queue_runs`; vitest „Stop ruft crawl.stop“; E2E Test 1 | ok |
| AI-071 (K4-32) Stopp über die App | `acceptance_d02b_suggest::stop_from_the_app_while_both_suggestion_requests_are_held` | ok |
| E14 (1): Bestätigung während des Crawls, ohne Bestätigung kein Request | app `confirmation_during_the_crawl`; vitest E14 (1) | ok |
| AI-020 Nachtrag 28.11.: nur „derselbe Auftrag“ bestätigt den laufenden Crawl | app `other_actions_do_not_confirm_a_running_crawl` | **B2** |
| Sperre laufender Crawl (K4-13, E14 (3)) | app `running_crawl_refuses_every_action`; vitest; E2E Test 1 | ok |
| Sperre unterbrochener Crawl (Hinweis de/en, Datei byte-gleich) | app `interrupted_crawl_refuses_every_action`; vitest | Läufe ok; **B3** (raiseBudget) |
| Sperre fremder Writer (cli, mcp-stdio; Hinweis AGENT-020) | app `foreign_writer_refuses_every_action`; vitest | ok |
| AI-017: Hinweis „<Anbieter> pausiert bis <Uhrzeit> (Rate-Limit)“ de/en, je Anbieter, verschwindet | core `ai017_register_…`; app `run_status_reports_one_pause_per_provider`, `run_status_shows_a_real_retry_after_pause_and_clears_it`; vitest (2) | ok |
| Kontextmenü: KI-Einträge nur im Tab AI Decisions, nur mit Schalter; übrige Tabs unverändert | vitest (2); E2E Test 2 (Internal mit/ohne Schalter gleich) | ok |
| UI-004: Schalter aus – nichts sichtbar, Commands mit Fehler | app `switch_off_every_command_of_the_package_fails`; vitest; E2E Test 2 | ok; **B4** (raiseBudget) |
| AI-039: Option automatische Ausführung (Standard an) | vitest | ok |
| E16: E2E Starten/Abbrechen/Starten im Browser | E2E Test 1 | ok (Lauf 2) |

## Matrix „Aktion × Status → gesendet“ (Soll = Ist in Kern und App)

Soll aus der Spec; Ist aus dem Mock-Log (Kern: `MATRIX core`, Lauf 1; App über `ai.decisionsRun`: `MATRIX app`, Lauf 3). Bis auf
die Zeilen mit „ja“ werden die Einträge nicht gesendet und bleiben unverändert; jeder gesendete endet `Success`. Cache-Einträge
der Erfolge waren gelöscht, sodass eine falsche Auswahl im Mock-Log sichtbar würde.

| Status | Starten | Fehlgeschlagene | Budget erhöhen | Refusals | Refusals + Modell (App) |
|---|---|---|---|---|---|
| Success, Success (cached) | nein | nein | nein | nein | nein |
| Refusal (echt, gecacht) | nein | nein | nein | **ja** | **ja** |
| Pending | **ja** | nein | nein | nein | nein |
| Pending (confirmation), Pending (consent) | **ja** | nein | nein | nein | nein |
| Pending (batch) | nein (U3) | nein | nein | nein | nein |
| Skipped (price unknown), Preis bekannt | **ja** (K4-100) | nein | nein | nein | nein |
| Skipped (scope/segment/empty input/policy/no capable model/image too large/unsupported format/no declared language/input unavailable) | nein | nein | nein | nein | nein |
| Budget exceeded | nein | **ja** | **ja** | nein | nein |
| Quota exceeded | nein | **ja** | nein | nein | nein |
| Error: Missing API key / Timeout nach 30 s / Invalid output / Missing answer / Batch expired / Connection failed / Output limit reached / 500 … | nein | **ja** | nein | nein | nein |

Ist = Soll in allen 27 × 4 (Kern) bzw. 27 × 5 (App) Zellen. Voranschlag (Items/Requests) = Lauf: Kern alle vier Aktionen;
App: Starten 4/4, Fehlgeschlagene 10 Einträge/5 Requests (Bündelung), Budget 1/1, Refusals 2/2.

## Befunde

- **B1 – Voranschlag von „KI-Analyse starten“ verändert die Crawl-Datei.** Rot: core `estimate_equals_run_for_start`,
  app `matrix_start`. Erwartet (Auftrag; AI-012 „Voranschlag zählt dieselben Einträge“, Voranschlag sendet nichts): nach
  `ai.costEstimate` unverändert. Ist: `Pending (confirmation)`, `Pending (consent)` und `Skipped (price unknown)` stehen danach
  auf `Pending` (Zählung stimmt: 4/4). Bricht der Nutzer den Voranschlag ab, zeigt der Tab falsche Status (Wartegrund weg,
  „Preis unbekannt“ als offen). Die übrigen Auswahlen sind korrekt (dort setzt der Bau die Zeilen zurück). **Blockiert 1.1: nein.**
- **B2 – Andere Aktionen bestätigen einen laufenden Crawl.** Rot: `other_actions_do_not_confirm_a_running_crawl`. Erwartet
  (AI-020, Nachtrag 28.11.2026: einzige Ausnahme „derselbe Auftrag“; die Aktionen sind bei laufendem Crawl deaktiviert): Ablehnung.
  Ist: `ai.decisionsRun {selection: "failed", confirmed: true}` antwortet `{"end":"Confirmed"}`, die wartenden Einträge gehen
  hinaus (5 Requests). Die Oberfläche sperrt die Aktionen; nur über den Command erreichbar. **Blockiert 1.1: nein.**
- **B3 – „Budget erhöhen“ schreibt in die Datei eines unterbrochenen Crawls.** Rot: `interrupted_crawl_refuses_every_action`.
  `ai.settingsSet {raiseBudget}` antwortet `{"lifted": false}`, die Datei ist danach nicht mehr byte-gleich (AI-020: alle
  KI-Aktionen deaktiviert, die Datei bleibt unverändert). Die Läufe selbst werden korrekt abgelehnt. Command gehört U01; Oberfläche
  sperrt. **Blockiert 1.1: nein.**
- **B4 – `raiseBudget` mit Schalter „KI (Vorschau)“ aus.** Rot: `switch_off_raise_budget_is_refused`. Ist: angenommen, Grenzen
  in der Crawl-Datei gesetzt (vorher keine). Erwartet (UI-004/E-2 b, Auftrag „Commands mit Fehler“): Fehler, nichts geschrieben.
  Command gehört U01; Oberfläche ohne Schalter unsichtbar. **Blockiert 1.1: nein.**
- **B5 – Voranschlag von „Neu analysieren“ zählt nicht ausführbare Einträge.** Rot:
  `reanalyse_after_a_new_version_skips_unavailable_inputs` (letzte Prüfung; der Lauf selbst ist korrekt: 22 Requests nur mit der
  Title-Frage, Textfrage 22 × `Skipped (input unavailable)`, kein Seitentext gesendet). Voranschlag 44 Einträge/44 Requests statt
  22/22: Kosten doppelt angezeigt, kann unnötig die Bestätigung auslösen. **Blockiert 1.1: nein.**

## Unklarheiten

- **U1** „Der Voranschlag verändert keinen Status“ steht so nicht in AI-012 (Kriterium des Auftrags); B1 beruht darauf.
- **U2** Teilbudgets bei „Budget erhöhen und fortsetzen“: Die Leiste erhöht nur das Crawl-Budget; ist „KI gesamt“ bzw. ein
  Aufgaben-Teilbudget erreicht, hilft das nicht (AI-013: „erhöht das erreichte Budget bzw. Teilbudget“). Spec ohne Kriterium.
- **U3** `Pending (batch)` bei „KI-Analyse starten“: Spec regelt nur Pause/Stopp/Fortsetzen („in allen Fällen unverändert“);
  als „nicht senden“ geprüft (Bau ebenso). In 1.1 ohne Batch ohne Wirkung.
- **U4** AI-038 „genau 1 Request an das gewählte Modell“: Mit `gpt-6-luna`/`responses` liefert der ai-mock für die Testfrage keine
  gültige strukturierte Antwort → Reparaturrunde (2 Requests je Refusal, `Error: Invalid output`). Geprüft: nur die Refusals, nur an
  das gewählte Modell, Spalten Quelle/Modell zeigen den neuen Weg; die Requestzahl nicht.
- **U5** Hinweistext bei laufendem Crawl ist nicht spezifiziert (nur „nicht aktiv“); geprüft wurde nur die Sperre.

## Gegenprobe (Lauf 2, kurzzeitiger Patch auf dem Mini, nicht committet, danach wiederhergestellt)

1. `Selection::BudgetExceeded` wählt wie „Fehlgeschlagene“ (`is_failed_status`) → `matrix_raise_budget_sends_only_budget_exceeded`
   rot („Quota exceeded: soll gesendet = false, ist = true“, „Error: Missing API key …“).
2. Cache-Umgehung für Refusals ausgeschaltet (`retry_refusals && false`) → `matrix_retry_refusals_bypasses_the_cache_only_for_refusals`
   rot („Refusal: soll gesendet = true, ist = false“) und `estimate_equals_run_for_retry_refusals` rot (Voranschlag 2 ≠ gesendet 0).

Log `/Volumes/osbuild/openspider/ai-d02b-tests-run2.log` (Abschnitt `gegenprobe`, rc=101, Wiederherstellung „restored“).

## Läufe (Mac mini, Baum `wt/fix-ai-preview-stale`, Sperre `heavy.lock`)

| Lauf | Sperre | Inhalt | Ergebnis | Log |
|---|---|---|---|---|
| 1 | 06:46:29 – 06:49:44 | fmt; Kern 11 Tests; Vorschlag 1; App (Kompilierfehler im Test); typecheck; vitest 17; check:static; Bridge; E2E | Kern 10/11 (B1), Vorschlag ok, vitest 17/17, typecheck/static ok, E2E Test 1 Zeitlimit 30 s des Tests (zu knapp), Test 2 ok | `/Volumes/osbuild/openspider/ai-d02b-tests-run1.log` |
| 2 | 07:28:17 – 07:30:11 | fmt; App 17; clippy; Gegenprobe; E2E | App: Namenszuordnung im Test falsch (korrigiert), clippy ok, Gegenprobe rot wie erwartet, E2E 2/2 ok | `/Volumes/osbuild/openspider/ai-d02b-tests-run2.log` |
| 3 | 09:49:42 – 09:50:27 | fmt; App 17; clippy | App 12/17 (rot: B1, B2, B3, B4, B5), fmt/clippy (`-p os-app -p os-ai --all-targets -D warnings`) ok | `/Volumes/osbuild/openspider/ai-d02b-tests-run3.log` |

Sperrzeit gesamt rund 6 Minuten. `cargo fmt --all --check`, Clippy, `typecheck` und `check:static` grün mit den neuen Tests.

## Nicht geprüft

- Zwei Anbieter mit echten Rate-Limit-Headern in einem Lauf (ai-mock sendet keine Rate-Limit-Header, AI-017 Testfixture): je
  Anbieter geprüft über das Register (`register_limiter`) und `ai.runStatus` sowie die Anzeige; echter Lauf nur mit
  `Retry-After` (OpenAI).
- Hinweis zum Schutzschalter (kein Rate-Limit; Spec verlangt keinen Text).
- Playwright nur Chromium, keine WebKit-Läufe; Kontextmenü „gegenüber vorher“ als Vergleich Internal mit/ohne Schalter (kein
  Lauf des Stands vor dem Paket).
- Ergebnisanzeige (D02a), Fragen-Oberfläche (D06), Preisdialog (U03; K4-100 über die Preisgrundlage des Kerns geprüft), Stopp-Knopf
  im Kopf.

# Unabhängige Abnahme: M4-K08 (AI-025) und Fix „Retry-After im Vorschlagslauf“

Stand: 02.12.2026, Zweig `acc/k08-retry` (main 3e6547c7 + `ai/k08` + `fix/suggest-retry-after`, Octopus-Merge ohne
Konflikt). Tests allein aus der Spec (08 AI-025, AI-010/AI-011; 04 INTEG-005; 08 AI-002/AI-017/AI-020/AI-071), ohne
Bauer-Berichte und ohne Bauer-Tests. Läufe auf dem Mac mini (Node im Baum `wt/fix-review-test`, Rust unter
`heavy.lock` im Baum `wt/ai-d03`).

## Urteile

| Paket | Urteil |
|---|---|
| A – M4-K08 „Aktualität von Standardmodellen und Preistabelle“ | **abgenommen mit Befunden** (A-1, A-2: Fehlermeldung ohne Anbieter bei Timeout/Verbindungsfehler; niedrig) |
| B – Fix „Retry-After im Vorschlagslauf“ | **abgenommen mit Befunden** (der Fix wirkt für OpenAI Responses, Anthropic, OpenRouter; B-1: Ollama wertet `Retry-After` gar nicht aus – vorbestehend, betrifft KI-Analyse und Vorschlagslauf gleich) |

## Paket A – Kriterium → Test → Ergebnis

Dateien: `tests/acceptance/k08-data-age.test.mjs` (16 Tests), `tests/acceptance/k08-catalog-check.test.mjs` (26 Tests),
Fixtures `tests/fixtures/ai/k08-acceptance/`. Lokaler HTTP-Server nur auf 127.0.0.1, zufälliger Port, wird beendet.

| Kriterium (AI-025) | Test | Ergebnis |
|---|---|---|
| Release-Check: 120 Tage → kein Abbruch | `120 Tage alt … kein Abbruch` | grün |
| 121 Tage → Abbruch, Meldung mit Datei, Eintrag, Datum (Standardmodelle) | `121 Tage alt (Prüfdatum der Standardmodelle) …` | grün |
| … ebenso bei einem verwendeten Preiseintrag (Tripel genannt) | `121 Tage alt nur bei einem verwendeten Preiseintrag …` | grün |
| nicht verwendeter Preiseintrag mit altem Datum → kein Abbruch | `nicht verwendeter Preiseintrag …` | grün |
| Eintrag ohne Datum (Preis bzw. Standardmodelle) | `… ohne Prüfdatum …` (2 Tests) | grün (Abbruch; Auslegung, s. U-2) |
| Datum in der Zukunft | `Prüfdatum in der Zukunft …` | grün (kein Abbruch, Warnung; s. U-2) |
| Schaltjahr 2028-02-29, Februarende 2027, Jahreswechsel | 3 Tests | grün |
| Zeitzone des Laufs (fester Prüftag; ohne Testuhr bei TZ +14/−11) | 2 Tests | grün |
| echte Datendateien heute und am 07.12.2026 grün | 2 Tests | grün |
| echte Datendateien: Ablauf genau nach 120 Tagen | `… Ablauf genau nach 120 Tagen …` | grün (letzter grüner Tag **2027-03-25**, ab 2027-03-26 bricht ein Release ab) |
| `release.yml`: genau ein neuer Schritt im `prepare`-Job, ohne Testuhr/Ausnahme | `release.yml: genau ein neuer Schritt …` | grün |
| Katalog-Check: Modell fehlt → genau diese Abweichung (Anbieter, Modell, Endpunkt) | `ein Standardmodell fehlt …`, `… jeden Endpunkt der Verwendung` | grün |
| alles vorhanden → keine Abweichung, kein Issue (`deviations=0`) | `alle Standardmodelle vorhanden …` | grün |
| OpenRouter-Preis abweichend → alter und neuer Wert | `abweichender OpenRouter-Preis …`, `… andere Schreibweise` | grün |
| Anthropic/OpenAI nur Existenz (K4-21) | `Anthropic/OpenAI ohne maschinenlesbare Preise …` | grün |
| Abschaltdatum 30 Tage → Meldung; 200 Tage/null → keine (Anthropic, OpenRouter, OpenAI) | 3 Tests, Grenze 120/121 Tage, Nicht-Standardmodell | grün |
| ohne Secrets: Exit 0, Hinweis, 0 Requests (auch leere Secrets wie in Actions) | 2 Tests | grün |
| ein Secret gesetzt → nur dieser Anbieter gefragt | `ein Secret gesetzt, zwei nicht …` | grün |
| Anthropic-Liste seitenweise (`has_more`/`last_id`) | `Anthropic-Liste über zwei Seiten …` | grün |
| 401/500 → klare Meldung (Anbieter, Status), kein falsches „Modell fehlt“ | 2 Tests | grün |
| Timeout → klare Meldung mit Anbieter | `Anbieter antwortet nicht (Timeout) …` | **rot (A-1)** |
| Verbindung abgelehnt → klare Meldung mit Anbieter | `Anbieter nicht erreichbar …` | **rot (A-2)** |
| Schlüssel in keiner Ausgabe (stdout, stderr, Issue, `GITHUB_OUTPUT`, Summary; auch wenn der Server ihn im Fehlertext spiegelt) | `assertNoKey` in 6 Tests + eigener Test | grün |
| Basis-URL-Überschreibung nur https/Loopback | `Basis-URL-Überschreibung …` | grün |
| Workflow: Zeitplan (wöchentlich) und `workflow_dispatch` | `Workflow: Zeitplan …` | grün |
| Rechte minimal: `issues: write` nur im Issue-Job, dieser ohne Anbieter-Secrets; Job mit Secrets ohne Schreibrecht | `Workflow: Rechte minimal …` | grün |
| Aktionen mit festem Commit-SHA | `Workflow: Aktionen mit festem Commit-SHA` | grün |
| kein Secret in `run:`-Zeilen, Secrets nur im env des Check-Schritts | `Workflow: kein Secret in run:-Zeilen …` | grün |
| Issue-Job nur bei Abweichungen, kein `${{ }}` im Skript (Injektion über Modellnamen) | `Workflow: Issue-Job …` | grün |

## Paket B – Kriterium → Test → Ergebnis

Datei: `crates/os-ai/tests/acceptance_retry_after.rs` (10 Tests). Eigene Testuhr des Limiters (`RecClock`) zählt jede
Wartezeit und lässt sie virtuell vergehen (keine Wanduhr gegen feste Grenze, daher kein Modul `zeitbudget`). Ein eigener
kleiner HTTP-Server vor dem ai-mock liefert die Fehler (Status, `Retry-After` als Zahl oder HTTP-Datum, Fehlerkörper in
Anbieterform) und reicht danach an den ai-mock durch. Vorschlagslauf über `tasks::suggest::Engine` (wie
`os-app::commands::ai_suggest::run_element`), KI-Analyse über denselben Aufruf wie `decisions::exec`.

| Kriterium | Test | Ergebnis |
|---|---|---|
| je Status (429, 500, 502, 503, 504, 529) und Element (Title, Meta Description): Wartezeit = Kopf (Sekunden) | `suggest_waits_retry_after_seconds_for_every_status_and_element` | grün |
| dasselbe mit HTTP-Datum (7 s, dann 5 s) | `suggest_waits_retry_after_http_date_for_every_status_and_element` | grün |
| ohne Kopf Backoff INTEG-005 (1/2/4/8/16 s; Zufallsjitter in 0,8·2^(n−1) … min(60, 1,2·2^(n−1)); 6 Requests) | `suggest_without_header_uses_the_integ_005_backoff` | grün |
| nicht lesbarer Kopf → Backoff | `suggest_unreadable_header_falls_back_to_backoff` | grün |
| Kopf 0 → keine Wartezeit | `suggest_header_zero_means_no_wait` | grün |
| sehr großer Kopf (86 400 s) → nicht auf Backoff/60 s gekürzt | `suggest_very_large_header_is_not_reduced_to_the_backoff_cap` | grün (Obergrenze: U-1) |
| Wiederholungszahl und Endstatus unabhängig vom Kopf | `suggest_retry_count_and_final_status_do_not_depend_on_the_header` | grün |
| Vorschlagslauf = KI-Analyse (Wartezeiten, Requests) je Anbieter, Status, Kopfform | `suggest_and_analysis_wait_the_same` | grün (auch Ollama: beide ignorieren den Kopf gleich) |
| alle Vorschlags-Anbieter (OpenAI Responses, Anthropic, OpenRouter, Ollama) | `suggest_honours_retry_after_for_every_provider` | **rot (B-1, nur Ollama, 24 Fälle)** |
| Budget: kein doppeltes Verbuchen bei Wiederholungen, keine offene Reservierung, gleiche Protokollzeilen/Kosten | `suggest_budget_is_booked_once_across_retries` (OpenAI, Anthropic, OpenRouter) | grün |

**Gegenprobe** (Lauf 2, auf dem Mini, nicht committet): In `crates/os-ai/src/tasks/suggest/run.rs:398` wurde
`failure.retry_after = retry_after.or(failure.retry_after);` durch `let _ = retry_after;` ersetzt → 8 von 10 Tests rot
(z. B. „Title 503: Wartezeiten [1s, 2s] (erwartet [6s, 6s])“, „KI-Analyse [6s, 6s], Vorschlagslauf [1s, 2s]“); grün
blieben nur die beiden Tests ohne gültigen Kopf. Datei danach zurückkopiert und geprüft (`EXIT restore 0`).

## Befunde

- **A-1 (niedrig)** – Timeout eines Anbieters: Der Check endet mit Exit 1, aber die Meldung lautet nur „The operation was
  aborted due to timeout“ – ohne Anbieter und Endpunkt. Fundstelle `scripts/ai/catalog-check.mjs:189` (Ablehnung von
  `fetchImpl` wird in `fetchModelList` nicht mit Anbieter/URL versehen). Roter Test: `k08-catalog-check.test.mjs`,
  „Anbieter antwortet nicht (Timeout) …“.
- **A-2 (niedrig)** – Verbindungsfehler: Meldung nur „fetch failed“. Gleiche Fundstelle und Ursache. Roter Test:
  „Anbieter nicht erreichbar (Verbindung abgelehnt) …“.
- **B-1 (niedrig, vorbestehend, nicht durch den Fix verursacht)** – Der Ollama-Adapter übergibt bei Fehlerantworten nie
  `Retry-After` (`crates/os-ai/src/adapters/ollama/mod.rs:625–629` in `send`, `http_failure(…, None)`), daher Backoff statt
  Kopf – im Vorschlagslauf und in der KI-Analyse gleich. INTEG-005 gilt für „jede Integration“. Roter Test:
  `suggest_honours_retry_after_for_every_provider` (nur die 24 Ollama-Fälle).

Beobachtung ohne roten Test: Scheitert ein Anbieter (401/500/Timeout), bricht der ganze Wochenlauf ab; die Ergebnisse der
anderen Anbieter gehen verloren, und es entsteht kein Issue (der Lauf ist rot). Die Spec sagt dazu nichts.

## Unklarheiten der Spec

- **U-1** INTEG-005 nennt für `Retry-After` keine Obergrenze (nur der Backoff hat 60 s; 01 CRAWL deckelt auf 60 s bzw.
  300 s). Der Fix wartet unbegrenzt (gezeigt: 1 Tag). Ob ein Deckel gewollt ist, muss die Spec entscheiden.
- **U-2** AI-025 regelt nicht, was der Release-Check bei fehlendem `verified_at` (Skript: Abbruch) oder einem Datum in der
  Zukunft (Skript: nur Warnung) tut. Ebenso nicht, ob „Prüfdatum eines Standardmodells“ ein Datum je Modell oder das
  eine `verified_at` von `task-defaults.json` ist (Skript: Datei-Datum).
- **U-3** Die echte `pricing.json` hat **keinen** OpenRouter-Eintrag; der Preisabgleich des Wochenchecks greift im
  Betrieb also nie. Ob OpenAI-Tabellenpreise gegen die OpenRouter-Angaben `openai/<modell>` geprüft werden sollen
  (AI-010, Nachtrag 24.11. „Preisabgleich“), legt die Spec nicht fest.
- **U-4** Format von OpenAI `shutdown_date` ist nicht festgelegt; getestet sind Datumstext und Unix-Zeit (beide grün).
- **U-5** Ob INTEG-005 (`Retry-After`) für den lokalen Ollama-Server gilt, ist nicht ausdrücklich gesagt (Grundlage B-1).

## Nicht geprüft

- AI-025 Kriterium 5 (App lädt keinen Katalog nach, Netzwerk-Wächter) – nicht Teil von K08.
- Ein echter Workflow-Lauf in GitHub Actions (Issue-Erzeugung mit `gh`) – nur statisch geprüft.
- Kein eigener App-Test (`crates/os-app/tests/acceptance_retry_after_app.rs`): Die App baut denselben `Engine` mit einem
  Limiter auf `TokioClock` ohne einspielbare Uhr; Wartezeiten wären dort nur über die Wanduhr messbar. Der App-Weg zeigt
  sonst nichts Eigenes (`run_element` reicht Adapter und Limiter unverändert an `Engine`).
- Budget-Test ohne Ollama (Preise 0, nichts zu verbuchen).

## Läufe

| Lauf | Zeit (Mini) | Schritt | Exit | Ergebnis |
|---|---|---|---|---|
| node1 | 06:40:32–06:41:06 | `node --test tests/acceptance/k08-data-age.test.mjs` | 0 | 16/16 |
| node2 | (dto.) | `node --test tests/acceptance/k08-catalog-check.test.mjs` | 1 | 24/26 (A-1, A-2) |
| run1 | 07:04:02–07:04:48 | `cargo test -p os-ai --test acceptance_retry_after` | rot¹ | 9/10 (B-1) |
| run1 | | `cargo fmt --all --check` | –¹ | |
| run1 | | `cargo clippy --locked -p os-ai -p os-app --all-targets -- -D warnings` | rot¹ | doppeltes `allow(dead_code)` in meiner Testdatei → behoben |
| run2 | 07:13:02–07:13:46 | `cargo test -p os-ai --test acceptance_retry_after` | 101 | 9/10 (B-1) |
| run2 | | `cargo fmt --all --check` | 0 | |
| run2 | | `cargo clippy --locked -p os-ai -p os-app --all-targets -- -D warnings` | 0 | |
| run2 | 07:13:46–07:14:01 | Gegenprobe (Patch, Test) | 101 | 2/10 (8 rot wie erwartet) |
| run2 | | Rücksetzen | 0 | Original wiederhergestellt |

¹ In Lauf 1 wurden die `$?` durch Quoting vom äußeren Shell ausgewertet (alle „EXIT 0“); Ergebnis aus dem Log
(„test result: FAILED“, „could not compile“). Lauf 2 als Skriptdatei mit korrekten Codes. Platte vor run1 48 GB, vor
run2 103 GB frei. Logs: `/Volumes/osbuild/openspider/acc-k08-retry-{node1,node2,run1,run2}.log`.

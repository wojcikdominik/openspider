# fix/q11-ignores – Ignores ohne gültigen Grund (Befund Q11-06)

Zweig `fix/q11-ignores` ab `main` (3e6547c7). Maßstab: `crates/os-parity/src/coverage/mx.rs`.
- Gültig für `--milestone M4` sind `valid_defer_reason(4, …)`: `M5:`, `P2:`, `Manuell:`, `Klärung K3-nn`/`K4-nn`/`K5-nn`, dazu `Benchmark…`.
- `wartet auf M4-<Paket>` gilt nur als D7-Platzhalter: in `crates/<crate>/tests/pending_m4_<kurz>.rs` eines **anderen** Pakets als des Zielpakets oder im E2E-Ordner eines anderen Pakets (`placeholder()`).
- Frontend-Gründe liest `frontend.rs`: zweites String-Argument von `test.fixme/skip(...)` bzw. `test.fixme(true, "Grund")` im Testkörper; JUnit liefert keinen Grund.

**Ergebnis:** Die Abdeckungsmessung mit `--strict` zählt 12 → 4 Ignores ohne gültigen Grund. Die übrigen 4 lassen sich ohne Werkzeug- oder Teständerung nicht beheben (Vorschläge unten). Testinhalte, Erwartungen und Zeitgrenzen sind unverändert.

## Je Stelle

| Stelle | alter Grund | neuer Grund bzw. Maßnahme | Begründung |
|---|---|---|---|
| `crates/os-ai/tests/pending_m4_k07.rs:29` | `wartet auf M4-K07 (1.2-Etappe, AI-019): Region und Richtlinie …` | `Klärung K4-18: wartet auf die 1.2-Etappe von M4-K07 (AI-019) – Region und Richtlinie …` | Platzhalter in der Datei des eigenen Zielpakets ist kein D7-Ort. Die 1.2-Etappe gemischter Pakete regelt K4-18 (offen, Planer). |
| `crates/os-analyze/tests/pending_m4_s01.rs:21` | `wartet auf M4-S01 (1.2-Etappe, K4-18): AI-122 Filter …` | `Klärung K4-18: wartet auf die 1.2-Etappe von M4-S01 – AI-122 Filter …` | wie oben (S01 gemischt, AI-122 = 1.2) |
| `crates/os-analyze/tests/pending_m4_s01.rs:43` | `wartet auf M4-S01 (1.2-Etappe, K4-18): AI-122 Issues …` | `Klärung K4-18: wartet auf die 1.2-Etappe von M4-S01 – AI-122 Issues …` | wie oben |
| `crates/os-app/tests/ai_cost_budget.rs:401` | `wartet auf M4-C01: Kostenfeld in --json-progress …` | `Klärung K4-18: wartet auf M4-C01 (Release 1.2) – Kostenfeld …` | Platzhalter außerhalb eines D7-Orts. C01 ist ein 1.2-Paket (Welle 12, E-1 b); K4-18 regelt die Messung je Release. |
| `crates/os-app/tests/ai_cost_consent.rs:239` | `wartet auf M4-K07 (1.2): AI-019 …` | `Klärung K4-18: wartet auf die 1.2-Etappe von M4-K07 – AI-019 …` | außerhalb D7, 1.2-Etappe von K07 |
| `crates/os-app/tests/ai_cost_settings.rs:339` | `wartet auf M4-K07 (1.2): AI-019 EU-Verarbeitung …` | `Klärung K4-18: wartet auf die 1.2-Etappe von M4-K07 – AI-019 EU-Verarbeitung …` | wie oben |
| `crates/os-app/tests/ai_cost_settings.rs:398` | `wartet auf M4-K07 (1.2): AI-019 Richtlinie wählbar …` | `Klärung K4-18: wartet auf die 1.2-Etappe von M4-K07 – AI-019 Richtlinie wählbar …` | wie oben |
| `apps/desktop/e2e/ai-cost/u01.spec.ts:203` | `test.fixme("…", async () => {})` ohne Grund | Im Körper `test.fixme(true, "Klärung K4-18: wartet auf die 1.2-Etappe von M4-K07 (AI-019)")` | `frontend.rs` liest den Grund nur aus dem Körper bzw. aus einem zweiten String-Argument; Playwright kennt kein zweites String-Argument. Der Test bleibt `fixme`. |
| `apps/desktop/src/features/ai/settings/settings-u01.test.tsx:153` und `:225` | `it.skip("wartet auf M4-K07 (1.2): …")` | **nicht geändert** | Für Vitest gibt es keine Form, die `frontend.rs` als Grund liest: `it.skip(titel, fn)` hat kein Grund-Argument, die Vitest-Typen erlauben keinen String als Optionen, `test.skip(true, …)` gibt es in Vitest nicht, und die Vitest-JUnit schreibt `<skipped/>` ohne Text. **Vorschlag:** Prüfer in `frontend.rs` ergänzen – bei `it.skip`/`test.skip` ohne Grund-Argument gilt ein Titel, der mit einem gültigen Grund beginnt (`Klärung K4-18: …`), als Grund; dann die beiden Titel umstellen. |
| `apps/desktop/e2e/acceptance/d06-questions.spec.ts:64` und `:95` | `test.skip(app.mode !== "bridge", "braucht den echten Kern (os-app-bridge)")` | **nicht geändert** (unabhängige Abnahme; keine gültige Form passt sachlich) | Bedingter Skip für den Lauf ohne Bridge (Mock-Transport, lokal). In der CI ist `OS_E2E_TRANSPORT=bridge`, die Bedingung trifft nie zu, die Tests liefen überall. Gemeldet wird er, weil `mx.rs` die M2-Regel `conditional_skip_proven` (`m2.rs`, B4-M2GATE) nicht übernimmt; zudem liest der Scanner hier den Testtitel („K4-98: …“) als Grund. Ein `Manuell:`- oder Klärungs-Grund wäre sachlich falsch. **Vorschlag:** die M2-Regel für bedingte Skips in `mx.rs` übernehmen (braucht Playwright-JUnit) oder die Skips entfernen, wenn der Mock-Lauf für diese Datei nicht mehr gebraucht wird. Dasselbe Muster gibt es in `e2e/header/enter-restart.spec.ts:23/97` (ohne M4-Tag, nicht gemeldet). |

## Platzhalter `wartet auf M4-<Paket>` mit gemergtem Paket

Gesucht in `crates/**`, `apps/desktop/src/**` und `apps/desktop/e2e/**`; gemergt laut `merged_via` bzw. `git log --first-parent main --grep 'Merge <kurz>'`.

| Stelle | Paket (gemergt) | Lauf mit `--include-ignored` | Ergebnis / Einschätzung |
|---|---|---|---|
| `crates/os-ai/tests/pending_m4_k05.rs:237` `log_sum_and_status_bar_tooltip_agree_to_one_micro_usd` | M4-U02 (`merged_via` 20031581) | rot: `not implemented: M4-U01` (`pending_m4_k05.rs:240`) | Kein Produktbefund: Der Körper ist ein Platzhalter (`unimplemented!`), es gibt keinen Test zum Entsperren. Laut Kommentar prüfen `cost_log::the_log_holds_no_page_content_and_its_sum_matches_the_budget_display` und `acceptance_v01_core::tight_budget_…` die Gleichheit schon. **Entscheidung nötig:** Platzhalter entfernen (abgedeckt) oder den Vergleich Summenzeile ↔ Tooltip als echten Test schreiben lassen (U02-Nacharbeit). Bis dahin unverändert (Grund formal gültig, D7-Ort). |
| `crates/os-ai/tests/pending_m4_k03.rs:11` `status_columns_show_the_integ_160_message_for_an_unreachable_ollama_server` | M4-D01 | rot: `panic!("Statusspalte und Zusatztext …")` | wie oben: Platzhalterkörper. Ob D01 die INTEG-160-Meldung in Statusspalte und Tooltip übernommen hat, ist nicht geprüft. Entscheidung nötig. |
| `crates/os-ai/tests/pending_m4_k03.rs:20` `advanced_tab_shows_ollama_default_of_one_concurrent_request` | M4-U01 | rot: `panic!("Konfigurationstest …")` | Platzhalterkörper. Der Inhalt ist in `acceptance_u01_settings::integ005_erweitert_zeigt_ollama_standard_1_und_bereich_1_bis_50` geprüft (grün in den K4-106-Läufen) → **Vorschlag:** Platzhalter entfernen. |
| `crates/os-ai/tests/pending_m4_k06.rs:55` `cache_parameterised_language_question_keeps_one_entry_per_code` | M4-D03 (gemergt, AI-057 aber 1.2-Etappe) | nicht gefahren (Körper `panic!`) | wartet sachlich auf die 1.2-Etappe von D03; formal gültig (D7-Ort). Vorschlag: bei Gelegenheit auf `Klärung K4-18: …` umstellen. |
| `crates/os-parity/tests/coverage_status.rs:268/288/294` | – | – | Testdaten des Werkzeugs in einem String, keine echten Ignores |

Für keinen dieser Fälle habe ich einen Grund `Klärung K4-nn` mit neuer Nummer gesetzt, weil es die Klärung noch nicht gibt; die Gründe bleiben formal gültig. Die Prüfung, ob ein Platzhalter auf ein gemergtes Paket wartet, sollte `mx.rs` mit `merged_via` selbst machen (vgl. Q11-07).

Nebenbefund der Messung: Drei Testnamen aus K4-19 kommen in `os-app` und `os-cli` gleich vor (`a_key_without_consent_sends_no_ai_request` u. a.); `os-parity` ordnet sie deshalb nicht zu („keine Gutschrift“). Das hat keine Wirkung auf den Status (die IDs sind über andere Tests belegt); umbenennen wäre möglich.

## Läufe (Mac mini, `heavy.lock`, `target-shared`; Testausgabe und Vitest-JUnit wie Q11: `q11-cov/q11-linux-f64.txt`, `q11-vitest.xml`; Merge-Historie `git log main` als Datei, 4 161 Zeilen)

Log `/Volumes/osbuild/openspider/q11fix-run1.log` (Sperre 06:24:10):

| Schritt | Exit |
|---|---|
| `os-parity` bauen (Basis `main` in `wt/ai-ki-schalter-base`) | 0 |
| Abdeckung vorher, `--strict` | 1 (erwartet; **12** Ignores ohne gültigen Grund) |
| `cargo fmt --all --check` | 0 |
| os-analyze `pending_m4_s01` | 0 |
| os-ai `pending_m4_k07`, `pending_m4_k05`, `pending_m4_k03`, `pending_m4_k06` | 0 |
| os-ai `pending_m4_k05 -- --include-ignored log_sum_…` | 101 (siehe oben) |
| os-ai `pending_m4_k03 -- --include-ignored …` (2 Tests) | 101 (siehe oben) |
| os-app `ai_cost_budget`, `ai_cost_consent`, `ai_cost_settings` | 0 |
| `os-parity` bauen (eigener Stand) | 0 |
| Abdeckung nachher, `--strict` | 1 (erwartet, 1.2-IDs offen; **4** Ignores ohne gültigen Grund) |
| `npm ci` / typecheck / `check:static` | 0 / 0 / 0 |
| Vitest `settings-u01.test.tsx` | 0 |
| Playwright `--list` (`e2e/ai-cost/u01.spec.ts`, `e2e/acceptance/d06-questions.spec.ts`, Chromium + WebKit) | 0 |

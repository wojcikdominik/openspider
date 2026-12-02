# Fix `fix/suggest-retry-after` – `Retry-After` im Vorschlagslauf bei 5xx/529 (Befund Q11-02)

Zweig `fix/suggest-retry-after` von `main` (3e6547c7), Worktree `openspider-wt/fix-suggest-retry-after`.

## 1. Spec

- 04 INTEG-005, Beschreibung: Wiederholung „bei HTTP 429 und vorübergehenden Serverfehlern (500, 502, 503, 504) … ein
  `Retry-After`-Header hat Vorrang“; Kriterium „`Retry-After: 7` … führt zu einer Wartezeit von mindestens 7 s vor der
  nächsten Anfrage an diesen Anbieter; der Header-Wert hat Vorrang vor dem Backoff.“ Die Obergrenze 60 s gilt für den
  Backoff, für den Kopf nennt die Spec keine Obergrenze.
- 08 AI-002: „HTTP 529 wird wie 503 nach INTEG-005 wiederholt.“ AI-017 verweist für Backoff und Wiederholung auf INTEG-005.
- Ergebnis: Für 5xx und 529 gilt dasselbe wie für 429 – der Kopf geht vor. So ist es in der KI-Analyse und im Limiter
  gebaut (`limits/mod.rs`, `run_classified`: `failure.retry_after` vor `backoff.delay`); keine Abweichung, kein
  Klärungsbedarf.

## 2. Ursache (am Code bestätigt)

Der Adapter liest `Retry-After` auch bei 5xx/529 und legt ihn in `AttemptFailure::retry_after` ab
(`adapters/shared.rs` `http_failure`, `anthropic/mod.rs` Zweig 529, `openai_responses/client.rs`). Der Vorschlagslauf
ruft je Versuch `AiProvider::execute_detailed`; dessen Ergebnis trägt nur `ProviderError` plus `ExecutionDetails`
(Request-ID, HTTP-Status) – `detailed_from_reply` (`shared.rs`) und der Fehlerzweig in `openai_responses/mod.rs`
warfen `retry_after` weg. `Metered` (`tasks/suggest/run.rs`) baut daraus mit `AttemptFailure::from` einen neuen
Fehler, und `From<ProviderError>` setzt `retry_after` nur für `RateLimited` (429). Bei 5xx/529 nahm der Limiter
deshalb den Backoff (1, 2, 4, 8, 16 s). Die KI-Analyse (`decisions/exec/mod.rs`) reicht das `AttemptFailure` des
Adapters unverändert an den Limiter und war nicht betroffen.

## 3. Änderung

- `provider.rs`: `ExecutionDetails` erhält `retry_after: Option<Duration>` und `ExecutionDetails::from_failure` (eine
  Umwandlung `AttemptFailure` → Angaben für alle Adapter).
- `adapters/shared.rs` (`detailed_from_reply`: Anthropic, OpenRouter, Ollama) und `adapters/openai_responses/mod.rs`
  nutzen `from_failure`.
- `tasks/suggest/run.rs` (`Metered`): setzt den `retry_after` der Angaben in das `AttemptFailure`, das an den Limiter
  geht – damit nimmt der Vorschlagslauf denselben Weg wie die KI-Analyse.
- Unverändert: Wiederholungszahl, Backoff-Kurve, Budget- und Protokolllogik.
- ai-mock (`os-testsite/src/mocks/ai/response.rs`): neues Testszenario `<status>-retry-after-<s>` (429, 500, 502, 503,
  504, 529 mit `retry-after: <s>`), **OS-Festlegung für den Test**; die Szenarioliste in 08 „Konventionen“ nennt es
  nicht (Vorschlag: dort ergänzen).

## 4. Kriterien → Tests

`crates/os-ai/tests/suggest_retry_after.rs` (ai-mock, zählende Testuhr: Wartezeiten des Limiters werden gezählt und
vergehen virtuell, keine Wanduhrgrenze):

| Kriterium | Test |
|---|---|
| INTEG-005/AI-071: 500, 503, 529 mit `retry-after: 0` bzw. `7` → Wartezeiten genau [0, 0] bzw. [7 s, 7 s], 3 Requests, `Success`, `Retries = 2` | `suggest_run_follows_retry_after_on_5xx_and_529` |
| 429 mit `retry-after: 0` beachtet (Vergleich); ohne Kopf Backoff 1 s, 2 s | `suggest_run_429_and_backoff_without_header` |
| Vergleich KI-Analyse (`run_classified` + `send`, Anthropic 529, `retry-after: 7`) → [7 s, 7 s]; derselbe Kopf in `execute_detailed` | `analysis_path_and_detailed_attempt_carry_the_same_retry_after` |

## 5. Läufe

Mac mini, `heavy.lock`, Baum `wt/fix-ai-preview-stale` (rsync, geänderte `*.rs` per touch), sra-run1 06:21:35–06:24:10,
Platte 56 GB frei; Logs `/Volumes/osbuild/openspider/sra-run1.log` und `sra-r1-*.log`. Hauptlauf mit `-- --skip zeitbudget::`.

| Schritt | Exit | Ergebnis | Log |
|---|---|---|---|
| `cargo fmt --all --check` | 0 | – | `sra-r1-fmt.log` |
| Beleg: `suggest_retry_after` mit `run.rs` von `main` (ohne Durchreichen in `Metered`) | 101 | 1 rot (`suggest_run_follows_retry_after_on_5xx_and_529`: Wartezeiten [1 s, 2 s] statt [0, 0]), 2 grün | `sra-r1-beleg.log` |
| os-ai: `suggest_retry_after`, `acceptance_k06_limits`, `acceptance_k10_limits`, `limits_breaker`, `limits_go_durations`, `limits_network`, `limits_rates`, `limits_retry`, `suggest_mock`, `suggest_post_pass`, `suggest_refusal_n01`, `suggest_review`, `suggest_rounds`, `suggest_support`, dazu `adapter_execute_detailed` | 0 | 3 + 23 + 6 + 5 + 3 + 1 + 5 + 12 + 7 + 9 + 3 + 3 + 12 + 0 + 4 passed | `sra-r1-osai.log` |
| os-app: `suggest_run_app`, `ai_suggest_v01`, `acceptance_v01c`, `acceptance_v01_app` | 0 | 6 (2 zeitbudget ausgelassen) + 11 + 17 + 13 passed | `sra-r1-osapp.log` |
| `cargo clippy --locked -p os-ai -p os-app --all-targets -- -D warnings` | 0 | – | `sra-r1-clippy.log` |

Die Ziele mit `suggest|limit|retry|backoff` im Namen stammen aus `ls crates/os-ai/tests | grep -iE …` (kein Ziel mit
`backoff`/`retry` außer `limits_retry` und dem neuen).

## 6. Fremde Dateien (K2-92)

| Datei | Grund |
|---|---|
| `crates/os-testsite/src/mocks/ai/response.rs` | neues Mock-Szenario `<status>-retry-after-<s>` für den roten Test (Abschnitt 3) |
| `crates/os-ai/src/provider.rs`, `adapters/shared.rs`, `adapters/openai_responses/mod.rs` | Stelle, an der der Kopf verloren ging (gemeinsame Adapter-Schnittstelle) |

## N1 – Ollama wertet `Retry-After` aus; HTTP-Datum im Limiter (Abnahme K08-Retry, Befund B-1)

Anlass: unabhängige Abnahme (`acc/k08-retry`, 80ead1f8): `suggest_honours_retry_after_for_every_provider` rot, 24 Fälle,
alle Ollama – der Adapter gab `Retry-After` nie weiter (`ollama/mod.rs` in `send`: `http_failure(…, None)`), vorbestehend,
KI-Analyse und Vorschlagslauf gleich. Entscheidung des Orchestrators (02.12.2026): INTEG-005 gilt für alle Adapter, auch
für den lokalen Ollama-Server; Variante (b): Das HTTP-Datum wertet der Limiter gegen seine Uhr aus.

**Zwischenstand (Lauf sra-n1-run1):** Nur Ollama mit `retry_after(&headers, wall_millis(None))` – Sekundenfälle grün, die
12 Datumsfälle rot (≈ 445 235 s Wartezeit: Datum 07.12.2026 der Testuhr gegen die Systemuhr vom 02.12.); dazu
`suggest_and_analysis_wait_the_same` rot (beide Wege lasen die Systemuhr zu verschiedenen Zeitpunkten). Ollama hat keinen
Limiter, und im Vorschlagslauf ruft `Metered` den Adapter über `execute_detailed` ohne Uhr auf.

**Änderung:**
- `limits/backoff.rs`: `parse_retry_after_parts` (Sekunden → Dauer, HTTP-Datum → Zeitpunkt in Unix-Millisekunden, nicht
  lesbar → keines von beiden) und `wait_until` (Zeitpunkt in der Vergangenheit oder genau jetzt → 0, ohne Überlauf).
  `parse_retry_after` bleibt unverändert.
- `limits/mod.rs`: `AttemptFailure::retry_at`; der Limiter nimmt `retry_after`, sonst `wait_until(retry_at, Uhr)`, sonst
  den Backoff – die Sekundenangabe geht vor, wenn beide gesetzt sind. Danach unverändert (Anbieterpause, Warten).
- `provider.rs`: `ExecutionDetails::retry_at`, `from_failure` übernimmt es; `tasks/suggest/run.rs` (`Metered`) reicht es
  wie `retry_after` an den Limiter.
- `adapters/ollama/mod.rs`, nur `send`: `Retry-After` über `parse_retry_after_parts` – Sekunden als `retry_after`, Datum
  als `retry_at`.
- Übrige Adapter (OpenAI Responses, Anthropic, OpenRouter): **unverändert gelassen** (kleinster Eingriff); sie rechnen das
  Datum schon im Adapter gegen die Uhr ihres Limiters (`wall_millis(limiter)`) bzw. – OpenAI – gegen `now_unix_millis` des
  HTTP-Clients. Nur die Erfolgs-Literale von `ExecutionDetails` (`shared.rs`, `openai_responses/mod.rs`) tragen das neue
  Feld (`None`).
- ai-mock (`os-testsite/src/mocks/ai/response.rs`): Testszenarien `<status>-retry-at-<unix-s>` (Kopf als IMF-fixdate) und
  `<status>-retry-junk` (nicht lesbarer Kopf), **OS-Festlegung für den Test**.
- Abnahmedatei unverändert übernommen (eeb9cf72).

**Eigene Tests** (`crates/os-ai/tests/suggest_retry_after.rs`, `// spec: INTEG-005`, Zeit nur über die zählende Testuhr):

| Kriterium | Test |
|---|---|
| HTTP-Datum +9 s → genau 9 s, Ollama und Anthropic, 429/503/529, Weg der KI-Analyse und Vorschlagslauf | `http_date_is_waited_on_the_limiter_clock_in_both_paths` |
| Datum in der Vergangenheit → 0; nicht lesbarer Kopf → Backoff (1 s), beide Wege (Ollama) | `past_date_waits_zero_and_an_unreadable_header_falls_back_to_backoff` |
| Limiter: `retry_at` gegen die eigene Uhr, Vergangenheit → 0, Sekunden gehen vor | `limiter_waits_until_retry_at_and_seconds_take_precedence` |

**Läufe** (Mac mini, `heavy.lock`, Baum `wt/fix-ai-preview-stale`; Logs `/Volumes/osbuild/openspider/sra-n1-run{1,2,3}.log`,
`sra-n1-r{1,2,3}-*.log`):

| Lauf | Schritt | Exit | Ergebnis |
|---|---|---|---|
| sra-n1-run1 (07:18:54–07:19:51, 103 GB frei) | fmt | 0 | – |
| sra-n1-run1 | os-ai: `acceptance_retry_after`, `suggest_retry_after`, Ollama-Ziele (Zwischenstand Systemuhr) | 101 | Ollama-Ziele grün; `acceptance_retry_after` 8/10 (Datumsfälle, s. o.) |
| sra-n1-run1 | clippy os-ai | 0 | – |
| sra-n1-run2 (07:24:35–07:27:32, 103 GB frei) | fmt | 1 | nur Umbrüche (Test, Mock), übernommen |
| sra-n1-run2 | os-ai, 28 Ziele (Liste unten) | 0 | alle grün; `acceptance_retry_after` **10/10** (auch `suggest_honours_retry_after_for_every_provider` und `suggest_and_analysis_wait_the_same`), `suggest_retry_after` 6/6 |
| sra-n1-run2 | os-app `acceptance_d02b_app` | 0 | 17 passed |
| sra-n1-run2 | `cargo clippy --locked -p os-ai -p os-testsite -p os-app --all-targets -- -D warnings` | 0 | – |
| sra-n1-run3 (07:28:58–07:29:35, 102 GB frei) | fmt | 0 | – |
| sra-n1-run3 | os-ai `suggest_retry_after`, `acceptance_retry_after` | 0 | 6 + 10 passed |
| sra-n1-run3 | clippy os-ai, os-testsite | 0 | – |

Testziele: `grep -l "retry_after\|AttemptFailure\|ExecutionDetails"` in `crates/os-ai/tests` → `acceptance_f01_preview`,
`acceptance_k01_*` (über `acceptance_k01_support`: `acceptance_k01_anthropic`, `acceptance_k01_openrouter`),
`acceptance_k06_limits`, `acceptance_k10_limits`, `acceptance_k10_status`, `acceptance_retry_after`,
`adapter_execute_detailed`, `adapter_ollama_breaker`, `adapter_openrouter`, `cost_q00`, `limits_breaker`,
`limits_go_durations`, `limits_network`, `limits_rates`, `limits_retry`, `status_values`, `status_values_q00`,
`suggest_retry_after`; in `crates/os-app/tests` → `acceptance_d02b_app`. Dazu `ls crates/os-ai/tests | grep -i ollama`
(`acceptance_k03_ollama`, `acceptance_k09_ollama`, `acceptance_key_echo_ollama`, `adapter_ollama`,
`adapter_ollama_breaker`, `fix_ai_key_echo_ollama`) sowie `adapter_anthropic`, `adapter_openai_responses` (Fehlerwege) und
`suggest_mock`, `suggest_refusal_n01` (`Metered`).

**Fremde Dateien (K2-92):**

| Datei | Grund |
|---|---|
| `crates/os-ai/src/limits/mod.rs`, `limits/backoff.rs` | Auswertung des HTTP-Datums im Limiter (Entscheidung (b)) |
| `crates/os-ai/src/adapters/ollama/mod.rs` | Befund B-1, nur `send` |
| `crates/os-testsite/src/mocks/ai/response.rs` | Testszenarien mit HTTP-Datum bzw. nicht lesbarem Kopf |
| `crates/os-ai/tests/acceptance_retry_after.rs` | Abnahmedatei aus `acc/k08-retry`, unverändert übernommen |

**Offener Punkt für den Planer (nicht gebaut):** Die Spec nennt für `Retry-After` bei KI-Anfragen keine Obergrenze (04
INTEG-005, 08 AI-017); die Crawl-Spec begrenzt denselben Kopf. Folge ohne Grenze, belegt in Lauf sra-n1-run1: Ein HTTP-Datum,
das 5 Tage vor der Uhr liegt (dort Testuhr gegen Systemuhr), ergab eine Wartezeit von ≈ 445 235 s; ebenso würde ein Server
mit falsch gehender Uhr oder ein großer Sekundenwert einen Anbieter tagelang pausieren. Vorschlag: Obergrenze wie beim
Crawl, nach Release 1.1.

PAKET FERTIG


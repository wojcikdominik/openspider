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

PAKET FERTIG

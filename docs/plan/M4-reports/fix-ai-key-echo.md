# Fix `fix/ai-key-echo` – Schlüssel im Anbietertext (K4-102) und ungültiger Schlüssel beendet den KI-Lauf (K4-54 (a))

Stand: 01.12.2026 · Zweig `fix/ai-key-echo` · Worktree `openspider-wt/fix-ai-key-echo` · Basis `main` `9d006193` + `ai/u03`
(zusammengeführt, Kopf `7d3e21e8`) · Bauer: Claude Opus 5.5. Gebaut und geprüft auf dem Haupt-Mac im eigenen Worktree,
jeder Lauf unter `/usr/bin/lockf -k …/.heavy-main.lock`, `CARGO_BUILD_JOBS=4 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
--locked`, nur ausdrücklich genannte Ziele. Kein Push, keine Manifeständerung, keine neue Abhängigkeit. Kein Test berührt
den Schlüsselbund des Systems (os-ai: Schlüssel direkt im Adapter; os-app: `Keychain`-Ersatz aus `ai_accounts_support.rs`
bzw. `MemorySecretStore`); Anbieter nur ai-mock bzw. lokaler Echo-Server auf Loopback; nur Testwerte `sk-TEST-…`.

`spec_ids`: AI-009 [M4] (Schlüssel erscheint nirgends), AI-020 [M4] (Statuswerte), mitgeprüft INTEG-001/INTEG-002 (Maske
`••••••••abcd`, Fehlertext `<Code> <Meldung des Anbieters>`).

## Ursache (mit Fundstellen, Stand vor dem Fix)

1. **K4-102.** Der Text einer Fehlerantwort gelangte ungefiltert in unsere Typen:
   - `adapters/shared.rs` `error_message` (`error.message` des Körpers) → `http_failure` → `ProviderError::Http.message`;
     ebenso `anthropic/mod.rs` und `openrouter/mod.rs` `classify_error`, `openai_responses/client.rs` `classify_error`
     (`ErrorBody.message`), `embeddings/openai.rs` `classify`.
   - Zusätzlich Anbietertext ohne Prüfung: `error.type`/`error.code` → `AttemptFailure.error_code` (Protokollspalte
     `Error Code`), Request-ID aus Header bzw. Körper → `Provider Request ID`, OpenRouter-Refusal-Text (Form b) →
     `Refusal Reason`, Sperrgrund `QuotaStop { message, error_code }` (sichtbar im `Debug` der Adapter), Transporttexte von
     `reqwest` (`AttemptFailure::from_reqwest`, enthalten die URL – bei einer Weiterleitung auch eine fremde URL).
   - `provider.rs` `ProviderError::status` macht daraus `AiStatus::HttpError { message }` = `Error: <Code> <Meldung>`;
     `decisions/exec` schreibt den Status in `ai_answers`, das Protokoll (`ai_requests`) schreibt Meldung, Fehlercode und
     Request-ID. Damit stand ein gespiegelter Schlüssel in der Crawl-Datei (auch im `-wal`), in den Exporten
     `AI:Request Log`/`AI Decisions:All Answers` und in allem, was diese Zeilen liest (CLI, MCP, Diagnose).
   - U03 hatte nur die Konto-Commands geschützt (`ai_accounts::finish_connect`, `KeyScrubber`).
2. **K4-54.** 401 ist nach INTEG-005 endgültig, aber jeder Eintrag war ein eigener Fehler: zehn Requests, dann der
   Schutzschalter (AI-017, 5 min), dann die nächsten zehn – der Lauf endete bei 22 Einträgen erst nach gut 10 min
   (`d05.md` R3; Test `run_queue_lifecycle.rs` `status_401_trips_the_breaker_after_ten_requests_without_retries`).

## Was geändert wurde

### K4-102 – genau eine Funktion, angewandt an der Quelle

- **`os_ai::keys::redact_key(text, key) -> String`** (`crates/os-ai/src/keys/mod.rs`), dazu `REDACT_MIN_RUN = 8`: ersetzt
  jede Stelle, die mit dem Schlüssel oder seiner URL-kodierten Form (RFC 3986) in mindestens 8 aufeinanderfolgenden
  Zeichen übereinstimmt – ganze Form, mit Leerraum drumherum, nach `Bearer `, URL-kodiert, jedes Teilstück ab 8 Zeichen –
  durch **eine** Maske je zusammenhängendem Treffer nach INTEG-002 (`ApiKeySecret::masked`, `••••••••abcd`). Schlüssel unter
  8 Zeichen nur ganz; leerer/nur Leerraum = nichts ersetzen; zeichenbasiert (kein Byte-Index, kein Panik-Pfad), O(|Text|·|Schlüssel|),
  idempotent (die Maske enthält kein Teilstück ab 8 Zeichen).
- **Anwendung dort, wo der Anbietertext zuerst in unsere Typen gelangt** (der Adapter kennt den gesendeten Schlüssel):
  - `adapters/shared.rs`: `redact_error`, `redact_failure` (Fehlerklasse inkl. `Http.message`, `Transport.message`,
    `OutputLimitReached.reason`, dazu `error_code`, `provider_request_id`), `redact_reply` (Refusal-Text, Stoppgrund,
    Request-ID, Parse-Fehlertext), `redact_attempt`.
  - Anthropic (`anthropic/mod.rs`): öffentliche `send`, `list_models`, `count_tokens` sind dünne Hüllen um die bisherigen
    Rümpfe (`*_unmasked`); `classify_error` maskiert Meldung und Fehlercode des Sperrgrunds.
  - OpenRouter (`openrouter/mod.rs`): `send` (inkl. Refusal-Text Form b) und `get_json` (`/models`, `/key`) als Hüllen;
    Sperrgrund maskiert. OpenRouter-Embeddings (`embeddings/openai.rs`): `embed_once` als Hülle, Sperrgrund maskiert.
  - OpenAI: die gemeinsame HTTP-Schicht `OpenAiHttp::send` (`openai_responses/client.rs`) – damit Responses, Decisions,
    Embeddings und beide Modelllisten –, Request-ID der 2xx-Antwort maskiert, Sperrgrund (`QuotaStop`) maskiert.
  - Ollama: Der Adapter von 1.1 sendet **keinen** Schlüssel (kein Feld, kein Header); es gibt nichts zu maskieren
    (Frage 6 unten).
  - Weil alle Wege über diese Hüllen laufen, sehen Status des Eintrags, `ai_answers`, `ai_requests` (`Error Message`,
    `Error Code`, `Provider Request ID`, `Refusal Reason`), Logs/Notizen, Command-Antworten, `Debug`, CLI/MCP, Exporte,
    Diagnosepaket und Absturzbericht den Schlüssel nicht mehr.
- **U03 umgestellt:** `ai_accounts::KeyScrubber::text` ruft je bekanntem Schlüssel `os_ai::keys::redact_key`;
  `mask_runs` entfällt, `SCRUB_MIN_RUN` ist jetzt `os_ai::keys::REDACT_MIN_RUN`. `percent_encoded` bleibt nur
  `#[cfg(test)]` für den unveränderten Modultest `provider_text_never_contains_the_key`. Wirkung gleich (Abweichung:
  zusammenhängende Treffer ergeben eine Maske statt mehrerer).

### K4-54 – Vorschlag (a), engste Lesart

- **Merken im Adapter, Sperren im Laufrahmen.** Nach einer Antwort mit HTTP **401** merkt sich der Adapter die
  Kontoablehnung (`adapters::shared::Rejection { http_status, message (maskiert), error_code }`): Anthropic und OpenRouter
  in ihrer `QuotaLatch` (jetzt Kontingent **und** Ablehnung, `reset` hebt beide auf), OpenAI im gemeinsamen
  `OpenAiAccount` (`clear_quota_stop` hebt beide auf). Der Adapter selbst sendet weiter (bestehende Adaptertests senden nach
  einem 401 erneut, z. B. `acceptance_k09_anthropic::error_and_output_limit_results_carry_the_request_id`).
- `decisions/exec` (`prepare`, direkt nach der Kontingentsperre; neue Methode `rejection`): Ist der Anbieter im Lauf
  abgelehnt, erhalten die Einträge des Bündels **ohne Request, ohne Protokollzeile und ohne Reservierung** den Status der
  Ablehnung `Error: 401 <maskierte Meldung>` (Zeile `Error: <HTTP-Code> <Meldung>` der Tabelle in AI-020). Geltungsbereich
  wie die Kontingentsperre: je KI-Lauf (Adapter je Lauf, E8; Warteschlange über alle Seitenblöcke einer Sitzung;
  `reset_run_latches` unverändert, weil die Rücksetzer beide Sperren aufheben). Bei n gleichzeitigen Anfragen können wie
  beim Kontingent höchstens die n schon gesendeten Requests ankommen.
- **Meldung an den Nutzer:** neue `RunNotice::ProviderRejected { provider, http_status }` (`run/job.rs`), Texte de
  „<Anbieter> hat den API-Schlüssel abgelehnt (HTTP 401); weitere Einträge dieses Anbieters wurden in diesem Lauf nicht
  gesendet.“, en „<Provider> rejected the API key (HTTP 401); further entries for this provider were not sent in this
  run.“ – nennt den Anbieter, nie den Schlüssel. App: über das vorhandene Feld `notices` des Ergebnisses von
  `ai.decisionsRun` (keine Änderung an `ai_run.rs` nötig). Warteschlange während des Crawls (App/CLI/MCP): Diagnosenotiz
  (`os_ai::run::notes`, `run/queue.rs` am Sitzungsende). `run/env.rs` `AdapterSet::rejections` liefert die Ablehnungen.

## Tabelle Weg → Test → Ergebnis

| Weg | Test (`// spec:`) | Ergebnis |
|---|---|---|
| Maskierung: ganz, Leerraum, `Bearer `, URL-kodiert, Teilstück | `os-ai --lib keys::tests::redact_key_masks_every_form` (AI-009) | grün |
| 8-Zeichen-Grenze (7 bleibt, 8 maskiert) | `…redact_key_boundary_is_eight_characters` | grün |
| mehrere Vorkommen, Idempotenz | `…redact_key_masks_all_occurrences` | grün |
| Sonderzeichen `+/=`, URL-kodierte Teilstücke | `…redact_key_handles_special_characters_and_url_encoding` | grün |
| leerer/Leerraum-Schlüssel, kurzer Schlüssel | `…redact_key_empty_and_short_keys` | grün |
| Mehrbyte-Zeichen, kaputtes UTF-8 (lossy) | `…redact_key_is_safe_at_utf8_boundaries` | grün |
| Adapter Anthropic/OpenRouter/OpenAI (Responses, Decisions-Modellliste, Embeddings, Modelllisten, `/key`), 401/402/403/429/500 mit Echo in Meldung, `type`, `code`, Request-ID; `Debug` inkl. Sperrgrund | `os-ai --test fix_ai_key_echo_adapters provider_errors_never_carry_the_key` (AI-009) | grün |
| Refusal-Text (OpenRouter Form b), Weiterleitung auf URL mit Schlüssel, abgebrochene Antwort, Zeitüberschreitung | `…refusal_redirect_truncation_and_timeout_never_carry_the_key` (AI-009) | grün |
| Kontoablehnung gemerkt (401 ja; 403/429/500 nein; OpenAI gemeinsam; `reset`) | `…a_401_is_recorded_as_account_rejection` (AI-020) | grün |
| K4-54 Lauf nach dem Crawl je Anbieter (OpenAI Decisions, Anthropic, OpenRouter): endet `Completed`, 1 Request, 1 Protokollzeile, 22 × `Error: 401 …`, 3 × `Skipped (scope)`, kein `Pending`, Meldung nennt Anbieter; neuer Lauf („Fehlgeschlagene erneut“) wieder genau 1 Request | `os-ai --test fix_ai_key_echo_run invalid_key_ends_the_run_after_one_request` (AI-020) | grün |
| K4-54 Warteschlange während des Crawls (Weg der CLI und App), Seiten in Blöcken | `…invalid_key_ends_the_queue_during_the_crawl` (AI-020) | grün |
| App `ai.decisionsRun` je Anbieter × 401/403/429/500: Volltextsuche über Crawl-Datei + `-wal`/`-shm`, Einstellungsordner (Profil, Einstellungen, Logs, Einwilligung), Export `AI:Request Log` und `AI Decisions:All Answers`, Diagnosepaket (entpackt) → 0 Treffer in allen Formen; Status mit Maske; bei 401 Lauf endet von selbst, 1 Request, 22 × `Error: 401`, `requests = 1`, `notices` nennt Anbieter | `os-app --test fix_ai_key_echo_app decisions_run_echo_never_reaches_any_file` (AI-009, AI-020) | grün |
| App `ai.suggestRun` (Title, OpenAI Responses) × 401/403/429/500: dieselbe Volltextsuche (ohne Decisions-Export) | `…suggestion_run_echo_never_reaches_any_file` (AI-009) | grün |
| Zieltest U03-N3 Teil 3 (Ignore entfernt, Inhalt unverändert) | `os-app --test ai_accounts_n3 a_key_echoed_during_an_ai_run_does_not_reach_the_crawl_file` (AI-009) | grün |
| CLI-Binary selbst | – (nur über `standalone_queue` → `DecisionQueue`, Test oben; `os-cli`-Tests nicht in meinen Pfaden) | nicht direkt geprüft |

## K4-54 – offene Fragen (engste Lesart gebaut; entschieden am 01.12.2026, siehe KEY-N1)

1. **403:** Gebaut ist nur **401** als Kontoablehnung. 403 ohne Refusal (Anthropic `permission_error`, OpenAI z. B. Region,
   OpenRouter-403 ohne `limit_source`) bleibt ein einzelner endgültiger Fehler je Eintrag mit Schutzschalter. Soll 403 (je
   Anbieter?) ebenfalls den Lauf für den Anbieter beenden? Umstellung: eine Konstante (`Rejection::STATUSES`).
2. **Status der nicht gesendeten Einträge:** gebaut `Error: 401 <maskierte Meldung der auslösenden Antwort>` (wörtlich aus
   dem Vorschlag, Zeile der AI-020-Tabelle). Alternative wäre ein eigener Text – dann neuer Statuswert (Spec-Nachtrag).
3. **Schutzschalter:** unverändert zählt das eine 401 als endgültiger Fehler (danach geht ohnehin nichts mehr hinaus).
   Soll die Ablehnung wie Spend-Cap-429/OpenRouter-402 „nicht zählen“ (AI-017, Nachtrag 26.11.2026)?
4. **Ab der wievielten Antwort:** gebaut ab der ersten 401-Antwort.
5. **Vorschlagslauf (`ai.suggestRun`) und andere Aufgaben:** K4-54 gilt dort **nicht** (eigener Lauf in
   `tasks/suggest/run.rs`, nicht in meinen Pfaden für K4-54): Jeder Eintrag sendet, 401 → Schutzschalter wie bisher. Die
   Maskierung gilt dort (Test oben). Auf die Vorschläge ausdehnen?
6. **Meldungstext** de/en der `RunNotice::ProviderRejected` ist meine Formulierung (bitte bestätigen bzw. ersetzen); in
   der Warteschlange während des Crawls und in der CLI gibt es nur die Diagnosenotiz, keine Ausgabe auf der Konsole.
7. **Spec-Nachtrag** in 08 AI-017/AI-020 und Eintrag K4-54/K4-102 in `w5-offene-fragen.md` stehen aus (Planer; nicht in
   meinen Pfaden).

## Rote Tests anderer Pakete (nicht geändert)

- `crates/os-ai/tests/run_queue_lifecycle.rs` `status_401_trips_the_breaker_after_ten_requests_without_retries` (D05):
  prüft das alte Verhalten (10 Requests, dann Schutzschalter) und wird mit K4-54 (a) rot – erwartet laut Vorschlag (a)
  („Anpassung des D05-Tests“). Neuer Sollwert: 1 Request, 22 × `Error: 401 …`, Lauf endet; siehe
  `fix_ai_key_echo_run.rs`. **Mit KEY-N1 b umgestellt (Freigabe des Orchestrators), siehe unten.**

## Verwandte Lecks (Punkt 4, nur gemeldet, nicht behoben)

1. **Antworttext des Modells** (Vorschläge, Decisions-Antworten, OpenAI-Refusal-Text aus 2xx-Körpern
   `openai_responses/mod.rs`/`openai_decisions`) wird nicht maskiert (der Schlüssel wird dem Modell nie gesendet; ein
   Proxy könnte ihn trotzdem einfügen). `redact_reply` maskiert nur Begleittexte.
2. **Integrationen außerhalb der KI** (`crates/os-integrations/src/http.rs` Verbindungstest, Z. ~300): ersetzt nur die
   exakte Form (`message.replace(token, "[redacted]")`) – keine URL-kodierte Form, keine Teilstücke, nicht die Maske nach
   INTEG-002. PSI-Ablehnungsgrund (`psi/remote.rs` `error_reason` → `status_line`) ist Anbietertext ohne Prüfung. PSI und
   Majestic senden den Schlüssel in der Query (`key=`, `app_api_key=`); die Fehlertexte dort sind heute feste Texte, jede
   künftige Übernahme von `reqwest`-Fehlertexten (enthalten die URL) würde ihn offenlegen. Empfehlung: `redact_key` dort
   ebenfalls nutzen (eigenes Paket).
3. **Ollama-Basis-URL mit Zugangsdaten** (`http://user:pass@host`): steht in `unreachable_message`, Transporttexten,
   Einstellungen und Diagnosepaket. Kein Schlüssel im Sinn von AI-009, aber ein Geheimnis.
4. **Gemini (1.2)** sendet den Schlüssel laut API in der Query; der Adapter muss beim Bau `redact_key` nutzen.
5. **Bildabruf** (`openai_responses/image.rs` `load`): Transporttexte enthalten die Bild-URL (z. B. signierte URLs mit
   Token) – fremde Geheimnisse, nicht unsere Schlüssel.
6. **Header-Dumps:** keine gefunden (Rate-Limit-Header werden nur ausgewertet, nicht gespeichert).

## Fremde Dateien (K2-92)

Keine Datei außerhalb der erlaubten Pfade geändert. Überschneidung mit D02b (`ai/d02b`, nicht gemergt):
`decisions/exec/mod.rs` (neue Methode `rejection` nach `quota_blocked`, 5 Zeilen in `prepare` direkt nach der
Kontingentsperre – nicht an `Selection` und nicht an den Zeilen zu `Skipped (price unknown)`), `run/job.rs` (Enum
`RunNotice` + 8 Zeilen nach `finish_run`), `run/queue.rs` (Notiz am Sitzungsende); `run/control.rs` unberührt.
Außerdem geändert (in `os-ai/src/**`): `adapters/shared.rs`, `adapters/anthropic/{mod,shared}.rs`,
`adapters/openrouter/mod.rs`, `adapters/openai_responses/client.rs`, `embeddings/openai.rs` (HTTP-Schicht der Embeddings),
`run/env.rs`. Hinweis zum Zieltest `ai_accounts_n3.rs`: Inhalt beschreibt das Ziel richtig; nur sein Kopfkommentar
(„bis zur Entscheidung ignoriert“, „Ergebnis 01.12.2026: ja“) ist jetzt veraltet (nicht geändert, nur der Ignore-Eintrag).

## Läufe

Alle Läufe auf dem Haupt-Mac, Logs unter `/private/tmp/claude-501/-Users-dominikwojcik-Projects-openspider/82f40e9d-25c7-47b0-ac63-31521cc05f0b/scratchpad/fix-key-echo-logs/` (Scratchpad, nicht im Repo). Zeiten aus `date` in den Logs.

| Nr. | Log | Start – Ende | Inhalt | Ergebnis |
|---|---|---|---|---|
| 01 | `01-warmup.log` | 04:24:36 – 04:26:41 | `cargo test -p os-app --test ai_accounts_n3 --no-run` (Abhängigkeiten) | EXIT 0 |
| 02 | `02-clippy.log` | ab 04:28:16 | clippy `-p os-ai -p os-app --all-targets -D warnings` nach dem Kern | EXIT 0 |
| 03 | `03-lib-n3.log` | ab 04:29:30 | `os-ai --lib keys::`, `os-app --test ai_accounts_n3` (Ignore entfernt) | 7 + 2 grün |
| 04 | `04-os-ai-full.log` | 04:30:49 – 04:35:38 | `cargo test -p os-ai --no-fail-fast` (Adapter sperrten noch selbst) | 2 rot: `acceptance_k09_anthropic::error_and_output_limit_results_carry_the_request_id` (→ Umbau „nur merken“), `run_queue_lifecycle::status_401_…` (erwartet) |
| 05–07 | `05-clippy.log` … `07-clippy.log` | ab 04:36:38 bzw. 04:37:16 | clippy mit den neuen Tests (Lint bzw. Typ korrigiert) | 07: EXIT 0 |
| 08 | `08-os-ai-new.log` | ab 04:37:31 | neue os-ai-Tests + `acceptance_k09_anthropic` | k09 grün; Leck im Fehlercode des Sperrgrunds gefunden (→ behoben) |
| 09 | `09-os-ai-new.log` | ab 04:38:05 | `fix_ai_key_echo_adapters`, `fix_ai_key_echo_run` | 3 + 2 grün |
| 10 | `10-os-app-new.log` | ab 04:38:26 | `os-app --test fix_ai_key_echo_app` | 2 grün |
| 11 | `11-os-app-required.log` | 04:39:20 – 04:43:49 | os-app: `acceptance_d05_app`, `acceptance_u03_*` (10), `acceptance_v01_app`, `acceptance_v01_e2e_fixture`, `acceptance_v01_mail`, `acceptance_v01b_scope`, `ai_accounts`, `ai_accounts_env`, `ai_accounts_n2`, `ai_accounts_n3`, `ai_accounts_run`, `ai_run_app`, `ai_run_crawl`, `ai_run_quit`, `ai_run_segments`, `ai_run_session`, `suggest_run_app`, `fix_ai_key_echo_app` | 27 Programme grün, EXIT 0 |
| 12 | `12-final.log` | 04:44:33 – 04:50:28 | `cargo fmt --all --check`; clippy `-p os-ai -p os-app --all-targets -D warnings`; `os-app --lib commands::ai_accounts`; `cargo test -p os-ai --no-fail-fast` (vollständig) | fmt 0, clippy 0, app-lib 0; os-ai: 139 Programme grün, 1 rot = `run_queue_lifecycle::status_401_trips_the_breaker_after_ten_requests_without_retries` (erwartet, siehe oben) |

Kein Lauf mit hartem Zeitlimit; volles Gate nicht gefahren (CI auf dem Integrationszweig). Platte vor jedem Lauf
75–83 GB frei. `target` des Worktrees nach Lauf 12 gelöscht.

## Nacharbeit KEY-N1 (01.12.2026, nach den Entscheidungen des Orchestrators)

Entscheidungen zu K4-54 (Spec: 08 AI-020, zwei Nachträge vom 01.12.2026, Commit `5f64459c`): 403 bleibt wie bisher; Status
`Error: 401 <maskierte Meldung der auslösenden Antwort>` wie gebaut; Schutzschalter unverändert; K4-54 gilt auch für den
Vorschlagslauf; Meldungstext de/en bestätigt. Damit sind die Fragen 1–6 oben erledigt; Frage 7 (Spec-Nachtrag) ist mit
`5f64459c` erledigt.

- **a) Vorschlagslauf** (`tasks/suggest/run.rs`, `provider.rs`, Adapter; Meldung in `os-app/src/commands/ai_suggest.rs`):
  Neue Trait-Methode `AiProvider::rejection` (Standard `None`; Anthropic, OpenRouter, OpenAI Responses/Decisions liefern
  die gemerkte Ablehnung ihrer Instanz). `Engine::run` beginnt mit der Ablehnung des Anbieters als Haltegrund (falls ein
  voriges Element des Laufs schon abgelehnt wurde), `send_round` setzt ihn nach der ersten 401-Antwort; danach geht kein
  Request mehr hinaus, übrige Einträge erhalten über den vorhandenen Halteweg (wie Budget) den Status der Ablehnung ohne
  Protokollzeile. `RunSummary::notices` trägt `RunNotice::ProviderRejected`; `ai.suggestRun` liefert sie als `notices`
  (Form wie `ai.decisionsRun`, je Anbieter einmal). Test: `os-app --test fix_ai_key_echo_app
  suggestion_run_ends_after_a_401` (Title + Meta Description, OpenAI): 1 Request am Anbieter, `end = Completed`,
  `requests = 1`, kein `Pending`, Fehlereinträge `Error: 401 …` mit Maske, Meldung nennt OpenAI – grün.
- **b) D05-Test** `run_queue_lifecycle.rs`: `status_401_trips_the_breaker_after_ten_requests_without_retries` umbenannt in
  `status_401_ends_the_run_for_the_provider_after_one_request`, neues Soll (1 Request, 22 × `Error: 401 …`, kein `Pending`,
  1 Protokollzeile, Lauf endet `Completed`), Kommentar mit Verweis auf K4-54 und KEY-N1 – grün. Weitere Tests mit dem
  alten 401-Verhalten: keiner, der den Lauf betrifft. `acceptance_k01_anthropic.rs` (Z. ~961, „Gegenprobe: 401 zählt“)
  prüft nur, dass 401 im Limiter für den Schutzschalter zählt – das gilt nach Entscheidung 3 weiter; grün, nicht geändert.
- **c) Kopfkommentar** von `ai_accounts_n3.rs` (Modulkommentar und Kommentar des Zieltests) auf den behobenen Stand
  berichtigt; Code unverändert.
- **d) Ollama-Server-URL mit Benutzerinfo** (`adapters/ollama/mod.rs`, `ai_accounts.rs`): `display_url` ersetzt
  `user:pass@` durch `••••••••@` (`USERINFO_MASK`, Maske nach INTEG-002 ohne sichtbare Zeichen); verwendet in
  `unreachable_message`, `UnreachableNotice::url`, in den Transporttexten aller Ollama-Requests (`transport_failure`) und
  in der Konto-Meldung „Server not reachable (<URL>)“ (`ai_accounts::run_test`). Gespeichert bleibt die URL unverändert.
  Diagnosepaket: Es bereinigt URLs mit Benutzerinfo bereits selbst (`os-app/src/diag.rs` `redact` → `redact_text` →
  `os_fetch::redact::text`, Ergebnis `<redacted>@`); keine Änderung nötig. Tests: `os-ai --test fix_ai_key_echo_adapters
  ollama_userinfo_never_appears_in_messages`, `os-app --test fix_ai_key_echo_app
  ollama_userinfo_never_in_messages_or_diagnostics` (Konto-Fehler und entpacktes Diagnosepaket ohne Benutzer/Passwort,
  Einstellung unverändert) – grün. **Offen (melden):** Das Feld `serverUrl` der Konto-Ansicht (`ai_accounts.rs`
  `account_view`, Wert der Einstellung zum Bearbeiten) zeigt die URL samt Benutzerinfo; es ist keine Meldung, sondern der
  Eingabewert – maskieren würde beim Zurückschreiben die Einstellung zerstören. Bitte entscheiden, ob die Oberfläche das
  Passwort im Feld verbergen soll (UI, nicht in meinen Pfaden).
- Hinweis Commits: Die Ollama-Änderung (d) liegt versehentlich im Commit von a (`857fe2eb`); `2ab20f68` enthält den Teil in
  `ai_accounts.rs`.

### Läufe KEY-N1

Logs unter `/private/tmp/claude-501/-Users-dominikwojcik-Projects-openspider/82f40e9d-25c7-47b0-ac63-31521cc05f0b/scratchpad/fix-key-echo-logs/`, Haupt-Mac, gleiche Regeln wie oben.

| Nr. | Log | Start | Inhalt | Ergebnis |
|---|---|---|---|---|
| 13 | `13-n1-clippy.log` | 04:55:38 | clippy `-p os-ai -p os-app --all-targets -D warnings` | Kompilierfehler im neuen Test (Formatargument), korrigiert |
| 14 | `14-n1-clippy.log` | 04:57:27 | clippy wie 13 | EXIT 0 |
| 15 | `15-n1-new.log` | 04:57:34 | `os-ai --test fix_ai_key_echo_adapters --test fix_ai_key_echo_run --test run_queue_lifecycle`; `os-app --test fix_ai_key_echo_app --test ai_accounts_n3` | 4 + 2 + 5 und 2 + 4 grün |
| 16 | `16-n1-final.log` | 05:00:06 – 05:09:12 | `cargo fmt --all --check`; clippy `-p os-ai -p os-app --all-targets -D warnings`; `os-app --lib commands::ai_accounts`; os-app `suggest_run_app`, `acceptance_v01_app`, `acceptance_v01_e2e_fixture`, `acceptance_v01_mail`, `acceptance_v01b_scope`, `ai_suggest_mismatch`, `ai_suggest_mismatch_threshold`, `ai_suggest_v01`, `fix_ai_key_echo_app`, `ai_accounts`, `ai_accounts_env`, `ai_accounts_n2`, `ai_accounts_n3`, `ai_accounts_run`, `acceptance_u03_*` (10), `acceptance_d05_app`; `cargo test -p os-ai --no-fail-fast` vollständig (inkl. `run_queue_lifecycle`) | fmt 0, clippy 0, app-lib 0, os-app 0, os-ai 0 – 165 Testprogramme grün, keiner rot |

`target` des Worktrees nach Lauf 16 gelöscht. Platte vor den Läufen 78–82 GB frei.

## Nacharbeit KEY-N2 (01.12.2026) – Vermutungen der unabhängigen Abnahme, Felder erfolgreicher Antworten

### Vermutungen – alle drei bestätigt und behoben

Beleg: neue Tests in `crates/os-ai/tests/fix_ai_key_echo_adapters.rs` gegen den Echo-Server (Modus `Success`: HTTP 200
**ohne** Request-ID-Header, jedes Begleitfeld spiegelt den Schlüssel). Ohne den Fix (Quellen von `os-ai/src`
zurückgestellt) rot – Logs `/private/tmp/claude-501/-Users-dominikwojcik-Projects-openspider/82f40e9d-25c7-47b0-ac63-31521cc05f0b/scratchpad/fix-key-echo-logs/17-n2-before-fix.log` und `18-n2-before-fix.log`; mit dem Fix grün (`19-n2-after-fix.log`).

| Nr. | Vermutung | Ursache (Fundstelle) | Test | vorher | nachher |
|---|---|---|---|---|---|
| 1 | Responses: Refusal-Text unmaskiert | `openai_responses/mod.rs` `parse_responses` (`ResponsesOutput::Refusal`); meine HTTP-Schicht maskierte bei 2xx nur die Header-Request-ID | `success_openai_responses_never_carry_the_key` | rot (Log 17: Refusal mit Klartext) | grün |
| 2 | Decisions: Refusal-Grund unmaskiert | `openai_decisions/answer.rs` `evaluate` (`QuestionResult::Refusal { reason }`); zusätzlich `InvalidOutput { detail }` mit dem unbekannten `type` aus der Antwort | `success_openai_decisions_never_carry_the_key` | rot (Log 18; Code wie bei 1) | grün |
| 3 | Ersatz-Request-ID aus der Antwort-`id` | `parse_responses` bzw. `parse_decisions` (`.or_else(|| body["id"])`) | beide Tests oben (`provider_request_id` = Maske) | rot (Log 18, beide) | grün |

**Fix** (eine Stelle je Adapter, nach dem Lesen der Antwort): `OpenAiHttp::redact` (Schlüssel des Kontos,
`redact_key`); `OpenAiResponses::send` maskiert Refusal-Text, Abbruchgrund (`Incomplete`, `OutputLimit`), Lesefehler und
Request-ID; `OpenAiDecisions::send` maskiert Refusal-Grund, Lesefehler und Request-ID. Der Antworttext (`Text`,
Antwortwerte) bleibt unverändert. Alle anderen Wege (`run`, `run_structured`, `decide`, `decide_with_images`,
`execute_detailed`) laufen über diese beiden `send`.

### Systematisch: Felder einer erfolgreichen Antwort (HTTP 200)

| Anbieter | Feld | gelesen / gespeichert bzw. angezeigt | durch `redact_key`? |
|---|---|---|---|
| alle | Antwortinhalt des Modells (Antwort, Begründung, `choice`, Vorschlagstext) | ja – siehe unten | **nein** (entschieden) |
| Anthropic | `request-id`-Header / `request_id` im Körper → `Provider Request ID` | ja (Protokoll, Export) | ja (`redact_reply`, seit K4-102) |
| Anthropic | `stop_reason`, `stop_details` (Refusal-Kategorie) → `Refusal Reason` | ja | ja (`redact_reply`) |
| Anthropic | `id` (`msg_…`), `model`, `type`, `role` | nicht gelesen (Request-ID ist nie die `id`) | – |
| Anthropic | `usage`-Zählwerte | Zahlen (`as_u64`), Text wird nicht übernommen | – |
| OpenRouter | `x-generation-id` bzw. Ersatz-`id` → `Provider Request ID` | ja | ja (`redact_reply`) |
| OpenRouter | `finish_reason`, `message.refusal` | ja (Stoppgrund, `Refusal Reason`) | ja (`redact_reply`) |
| OpenRouter | `model`, `provider`, `system_fingerprint`, `native_finish_reason` | nicht gelesen | – |
| OpenRouter | `usage.cost` usw. | Zahlen (`ReportedCost`); Text nicht übernommen | – |
| OpenRouter | `/key`: `limit_reset` (Anzeige Kontostand) | ja (Konto-Ansicht) | **jetzt ja** (KEY-N2, `key_balance`) |
| OpenRouter | `/key`: `label` | nicht gelesen | – |
| OpenAI Responses | `x-request-id` | ja | ja (HTTP-Schicht, seit K4-102) |
| OpenAI Responses | Ersatz-`id`, Refusal-Text, `incomplete_details.reason`, Lesefehler | ja | **jetzt ja** (KEY-N2) |
| OpenAI Responses | `model`, `system_fingerprint`, `status` | `status` nur verglichen, Rest nicht gelesen | – |
| OpenAI Decisions | Ersatz-`id`, Refusal-Grund, Lesefehler (`type`) | ja | **jetzt ja** (KEY-N2) |
| OpenAI Decisions | Antwortwerte (`probability`, `choice`, `score`, `confidence`) | Zahlen bzw. gegen die Optionen der Frage geprüft (gespeichert wird unser Optionswert) | – |
| OpenAI Embeddings | `x-request-id` | ja | ja (HTTP-Schicht) |
| OpenRouter Embeddings | Header/Ersatz-`id` | ja | ja (seit K4-102) |
| Ollama | `model`, `done_reason` | Stoppgrund ja | entfällt (Ollama sendet keinen Schlüssel) |
| Modelllisten | Anthropic `id`, Fähigkeiten-Namen; OpenAI `id`; OpenRouter `id`, `name`, Preise (Zahlen), `supported_parameters`; Ollama `name`/`model`, `details.family` | Anzeige (Konten, Modellwahl, Preisdialog), die gewählte Modell-ID im Profil (`ai.tasks`), in `ai_answers`/`ai_requests` und Exporten | **nein** – bewusst nicht geändert: Die Modell-ID ist Schlüssel für Routing, Preis und Cache; eine Maskierung würde das Modell unbrauchbar machen. Bitte entscheiden, ob Namen (`name`, Fähigkeiten) maskiert werden sollen oder eine Modell-ID mit Schlüsselteil abgewiesen werden soll. |

**Wo der Antwortinhalt des Modells landet (nicht maskiert, so entschieden):** Decisions-Ergebnisse in `ai_answers`
(`answer_json`, Wertespalten der Fragen) und im Ergebnis-Cache (AI-015); Vorschläge in der Vorschlagstabelle
(`os_store::ai::suggestions`, Kandidaten samt Prüfhinweisen) und im Cache; daraus die Tabs/Spalten der Oberfläche, die
Exporte „AI Decisions:All Answers“ und die Vorschlags-Exporte, die MCP-Werkzeuge (`url_details`, `query_urls`,
`sql_query`) und CLI-Exporte. Begründungen (Reasoning) werden nicht übernommen (Anthropic `thinking` verworfen,
`reasoning_tokens` nur als Zahl).

### Läufe KEY-N2

Logs unter `/private/tmp/claude-501/-Users-dominikwojcik-Projects-openspider/82f40e9d-25c7-47b0-ac63-31521cc05f0b/scratchpad/fix-key-echo-logs/`, Haupt-Mac, gleiche Regeln wie oben (Platte 82 GB frei).

| Nr. | Log | Start – Ende | Inhalt | Ergebnis |
|---|---|---|---|---|
| 17 | `17-n2-before-fix.log` | ab 05:38 | neuer Test ohne den Fix (Quellen `os-ai/src` per `git stash` zurückgestellt, danach wiederhergestellt) | rot: Responses-Refusal im Klartext |
| 18 | `18-n2-before-fix.log` | ab 05:39 | die drei getrennten KEY-N2-Tests ohne den Fix | alle 3 rot (Ersatz-`id` Responses und Decisions, `limit_reset` von `/key`) |
| 19 | `19-n2-after-fix.log` | ab 05:40 | `os-ai --test fix_ai_key_echo_adapters` mit dem Fix | 7 grün |
| 20 | `20-n2-final.log` | 05:40:30 – 05:48:59 | `cargo fmt --all --check`; clippy `-p os-ai -p os-app --all-targets -D warnings`; os-app `fix_ai_key_echo_app`, `acceptance_u03_*` (10); `cargo test -p os-ai --no-fail-fast` vollständig | fmt 0, clippy 0, os-app 0, os-ai 0 – 150 Testprogramme grün, keiner rot |

`target` des Worktrees nach Lauf 20 gelöscht.

## Nacharbeit KEY-N3 (01.12.2026) – Modelllisten

Entscheidung des Orchestrators: Anzeigenamen laufen durch `redact_key`; Modell-IDs werden nie maskiert – enthält eine ID
den gesendeten Schlüssel oder ein Teilstück ab 8 Zeichen (Erkennung wie `redact_key`, auch URL-kodiert), wird der
Listeneintrag verworfen.

- **Gebaut:** `adapters/shared.rs` `screen_models` (Erkennung: `redact_key(id) != id`, also genau dieselbe Regel;
  Anzeigenamen maskiert; Diagnosenotiz „Modellliste <anbieter>: <n> Eintrag/Einträge verworfen (Modell-ID enthält den
  API-Schlüssel)“ in `os_ai::run::notes`, ohne Schlüssel und ohne ID). Angewandt an allen Stellen, an denen Modelllisten
  gelesen werden: Anthropic `list_models` (nach dem Blättern, vor dem Modell-Cache; `display_name`), OpenRouter
  `list_models` (vor dem Modell-Cache; `name`), OpenAI gemeinsames `list_models` von Responses und Decisions
  (`OpenAiHttp::screen_model_ids`; OpenAI liefert keine Namen). Ollama sendet keinen Schlüssel und ist nicht betroffen.
  Der Verbindungstest (`ai_accounts::run_test`) und die Modellwahl lesen nur diese Listen; die Modellzahl zählt damit die
  verbleibenden Einträge, ein verworfener Eintrag ist nicht wählbar (auch nicht über den Modell-Cache der Adapter).
- **Tests** (`// spec: AI-009 [M4]`): `os-ai --test fix_ai_key_echo_adapters
  model_lists_drop_ids_with_the_key_and_mask_names` – je Anbieter ein sauberer Eintrag mit Schlüssel im Namen und ein
  Eintrag mit Schlüssel in der ID (Anthropic ganz, OpenRouter URL-kodiert, OpenAI als 9-Zeichen-Teilstück): sauberer
  Eintrag da, Name maskiert, vergifteter fehlt (auch `cached_model`), Notiz je Anbieter, kein Schlüssel in Ergebnis,
  `Debug` oder Notizen – grün. `os-app --test fix_ai_key_echo_app poisoned_model_lists_never_expose_the_key` – Verbinden
  je Anbieter mit vergifteter Liste: `modelCount` = Fixture + sauberer Zusatz, kein Schlüssel in `ai.accountsTest`,
  `ai.accountsList`, `Debug`, Notizen und keiner Datei des Einstellungsordners (Logs, Einstellungen) – grün. Das Profil
  enthält nur gewählte Modelle; ein verworfener Eintrag ist nicht wählbar, also nicht im Profil.
- Testkorrektur unterwegs: Der Echo-Server des os-ai-Tests verglich bei 2xx-Antworten den Pfad samt Query (Anthropic
  `…/models?limit=1000`); Pfad jetzt ohne Query (Log 21 rot, Log 22 grün).

### Läufe KEY-N3

Logs unter `/private/tmp/claude-501/-Users-dominikwojcik-Projects-openspider/82f40e9d-25c7-47b0-ac63-31521cc05f0b/scratchpad/fix-key-echo-logs/`, Haupt-Mac, gleiche Regeln wie oben (Platte 82 GB frei).

| Nr. | Log | Start – Ende | Inhalt | Ergebnis |
|---|---|---|---|---|
| 21 | `21-n3-new.log` | ab 05:51:08 | clippy `-p os-ai -p os-app --all-targets -D warnings`; `os-ai --test fix_ai_key_echo_adapters`; `os-app --test fix_ai_key_echo_app` | clippy 0; os-ai 7 grün, 1 rot (Testfehler: Pfad mit Query, siehe oben); os-app 5 grün |
| 22 | `22-n3-ai.log` | ab 05:55:06 | `os-ai --test fix_ai_key_echo_adapters` nach der Testkorrektur | 8 grün |
| 23 | `23-n3-final.log` | 05:55:24 – 06:02:11 | `cargo fmt --all --check`; clippy `-p os-ai -p os-app --all-targets -D warnings`; os-app `fix_ai_key_echo_app`, `ai_accounts`, `ai_accounts_env`, `ai_accounts_n2`, `ai_accounts_n3`, `ai_accounts_run`, `acceptance_u03_*` (10); `cargo test -p os-ai --no-fail-fast` vollständig | fmt 0, clippy 0, os-app 0, os-ai 0 – 155 Testprogramme grün, keiner rot |

`target` des Worktrees nach Lauf 23 gelöscht.

## Nacharbeit KEY-N4 (01.12.2026) – Testrennen unter Windows

- **Befund (GitHub-CI, Windows, Stand `7e09dc0b`):** `decisions_run_echo_never_reaches_any_file` – „openai 401: der Lauf
  endet von selbst (K4-54)“. **Ursache im Test, nicht im Produkt:** `finish_or_cancel` brach den Lauf auch bei 401 ab,
  sobald zwei `Error: …`-Status in der Datei standen. Bei 401 schreibt der Lauf nach der ersten Antwort die übrigen 21
  Status bündelweise selbst (`decisions/exec` `prepare`, je Bündel ein `upsert`) und endet danach; sieht der Test die
  ersten zwei vorher, bricht er ab und `ended` ist `false`. Dass der Lauf selbst endet, belegen
  `fix_ai_key_echo_run::invalid_key_ends_the_run_after_one_request` (ohne Abbruchpfad) und der D05-Test.
- **Änderung:** Abbruchbedingung nur bei 403/429/500 (`status != 401 && …`), bei 401 Warten auf das Ende (Wartepunkt
  mit Obergrenze 120 s in `finish_or_cancel`, kein Zeitbudget); ebenso im Vorschlagslauf-Test
  `suggestion_run_echo_never_reaches_any_file`. Geprüft und unverändert: `suggestion_run_ends_after_a_401` (bricht nie ab),
  `crates/os-ai/tests/fix_ai_key_echo_run.rs` (beide Tests warten ohne Abbruchpfad). Erwartungen unverändert.
- **Nachweis:** Log `/private/tmp/claude-501/-Users-dominikwojcik-Projects-openspider/82f40e9d-25c7-47b0-ac63-31521cc05f0b/scratchpad/fix-key-echo-logs/24-n4.log` (06:03:44 – 06:08:44): fmt 0, clippy `-p os-ai -p os-app --all-targets -D warnings` 0,
  `os-ai --test fix_ai_key_echo_run` 2 grün, `os-app --test fix_ai_key_echo_app` 20-mal hintereinander je 5 grün
  (3,43–3,51 s), kein Fehlschlag. `target` danach gelöscht.

## Nacharbeit KEY-N5 (01.12.2026) – Befund B-4, Ollama-Zugangsdaten

### B-4 (OpenAI Responses `status: "incomplete"`) – bestätigt für 7e09dc0b, abgedeckt seit KEY-N2

`run_structured` → `run_once` → `OpenAiResponses::send` (`openai_responses/mod.rs`); dort maskiert seit KEY-N2
`redact_responses` den Grund in `ResponsesOutput::Incomplete`, aus dem `raw_answer` `response incomplete (<grund>)` bildet.
Neuer Test `os-ai --test fix_ai_key_echo_ollama incomplete_reason_is_masked_in_run_structured` (Schlüssel im
`incomplete_details.reason`, Lauf über `run_structured` mit Limiter und Reparatur): Ergebnis enthält nur
`content_filter ••••••••…` – grün, auch im Gegenlauf ohne die KEY-N5-Änderungen (Log `26-n5-before-fix.log`), weil der
Weg seit KEY-N2 maskiert ist. Auf 7e09dc0b war er rot (Befund der Abnahme).

### Ollama-Zugangsdaten in der URL – bestätigt und behoben

- **Ursache:** Die volle Basis-URL diente als Kennung: `EmbeddingKey::new` (`provider.endpoint_url()` →
  `ai_cache.endpoint`), `decisions/exec` `endpoint_base` (Cache-Schlüssel der Decisions), `tasks/suggest/run.rs`
  `cache_key` (`Engine::base_url`, gesetzt in `os-app` `ai_suggest.rs` aus den Einstellungen), dazu `Debug` von
  `OllamaConfig`/`OllamaAdapter` und `ProviderSetup` (`base_urls`). Proxy-Texte mit `Basic <base64>` wurden
  ungeprüft übernommen.
- **Fix (alles in `os-ai`, vor der Ablage abgefangen; `os-store` unverändert):** `adapters::shared::strip_userinfo`
  (`http://user:pass@host/x` → `http://host/x`, ohne Benutzerinfo unverändert) für alle drei Cache-Schlüssel und das
  `Debug` von `ProviderSetup`; `OllamaConfig` mit eigenem `Debug` (`display_url`); `ollama::hide_credentials` in allen
  Fehlertexten von Ollama (Transport und HTTP-Körper von `/api/tags`, `/api/chat`, `/api/embed`): `user:pass` (roh und
  prozentdekodiert), `base64(user:pass)` (deckt `Basic <base64>` ab) und das Passwort allein ab 8 Zeichen → `••••••••`.
  Für die Verbindung gilt weiter die volle URL.
- **Bestehender Cache:** Ohne Benutzerinfo ist der Schlüssel unverändert (Test: `EmbeddingKey` gleich `endpoint_url`);
  mit Benutzerinfo ist er jetzt gleich dem ohne – ein Nutzer, der Zugangsdaten nachträgt, behält seinen Cache.
- **Tests** (`// spec: AI-009 [M4]`): `os-ai --test fix_ai_key_echo_ollama`
  `ollama_credentials_never_reach_the_crawl_file` (Embeddings mit `StoredEmbeddingCache` in eine Crawl-Datei;
  Volltextsuche über Datei, `-wal`, `-shm` bei offener und geschlossener Datei; `Debug`; Schlüssel unverändert ohne
  Benutzerinfo) und `ollama_proxy_echo_never_carries_credentials` (Proxy-Echo bei 401 und 407: Modellliste, Verbinden,
  Chat, `execute_detailed`, Embeddings, `Debug`) – ohne den Fix rot (Log 26), mit Fix grün; `os-app --test
  fix_ai_key_echo_app ollama_proxy_echo_never_reaches_answers_or_diagnostics` (Verbinden über die App hinter einem
  Proxy-Echo: Fehler der Konto-Antwort, `ai.accountsList`, `Debug`, Notizen und entpacktes Diagnosepaket ohne
  Passwort/`user:pass`/Base64) – grün.
- **Nicht geprüft:** Ein Decisions- oder Vorschlagslauf über Ollama mit Zugangsdaten bis in die Crawl-Datei und die Exporte
  (die Testhilfen der Läufe kennen nur Mock-URLs ohne Benutzerinfo); abgedeckt ist der Weg über dieselbe Kennungsfunktion
  `strip_userinfo` in `decisions/exec` und `tasks/suggest/run.rs`. Offen bleibt wie in KEY-N1 d das Feld `serverUrl` der
  Konto-Ansicht (Eingabewert der Einstellung, trägt die URL samt Zugangsdaten; der App-Test nimmt ihn ausdrücklich aus).
- Nicht gebaut (Entscheidung): Base64- oder umgeschriebene Formen des API-Schlüssels bei Anthropic/OpenAI/OpenRouter.

### Läufe KEY-N5

Logs unter `/private/tmp/claude-501/-Users-dominikwojcik-Projects-openspider/82f40e9d-25c7-47b0-ac63-31521cc05f0b/scratchpad/fix-key-echo-logs/`, Haupt-Mac, gleiche Regeln wie oben (Platte 82 GB frei).

| Nr. | Log | Start – Ende | Inhalt | Ergebnis |
|---|---|---|---|---|
| 25 | `25-n5-new.log` | ab 06:16:55 | clippy `-p os-ai -p os-app --all-targets -D warnings`; `os-ai --test fix_ai_key_echo_ollama --test fix_ai_key_echo_adapters` | clippy 0; 3 + 8 grün |
| 26 | `26-n5-before-fix.log` | ab 06:19:22 | `os-ai --test fix_ai_key_echo_ollama` ohne die KEY-N5-Quellen (`git stash`, danach wiederhergestellt) | 2 rot (Cache-Schlüssel mit `user:pass`, Proxy-Echo mit Passwort/Base64), B-4 grün (seit KEY-N2) |
| 27 | `27-n5-app.log` | ab 06:19:52 | `os-app --test fix_ai_key_echo_app` | 6 grün |
| 28 | `28-n5-final.log` | 06:21:31 – 06:28:31 | `cargo fmt --all --check`; clippy `-p os-ai -p os-app --all-targets -D warnings`; os-app `fix_ai_key_echo_app`, `ai_accounts`, `ai_accounts_env`, `ai_accounts_n2`, `ai_accounts_n3`, `ai_accounts_run`, `acceptance_u03_*` (10); `cargo test -p os-ai --no-fail-fast` vollständig | fmt 0, clippy 0, os-app 0, os-ai 0 – 156 Testprogramme grün, keiner rot |

`target` des Worktrees nach Lauf 28 gelöscht.

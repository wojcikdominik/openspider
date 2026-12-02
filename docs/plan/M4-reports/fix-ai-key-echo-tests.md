# Abnahme fix/ai-key-echo (unabhängiger Testagent)

Stand: 01.12.2026. Geprüft nur aus `docs/spec/08-ai.md` (AI-009, AI-014, AI-020 mit den Nachträgen K4-102 und K4-54 vom
01.12.2026), `docs/spec/04-custom-integrations.md` (INTEG-002) und `docs/spec/06-output-ops.md` (OUT-243/OUT-244) sowie
den Festlegungen des Orchestrators im Verlauf (Modell-IDs verwerfen, Antwortinhalt nicht maskieren, Ollama-Zugangsdaten
als Soll seit KEY-N5). Bericht und Tests des Bauers wurden nicht gelesen.

- Zweig `fix/ai-key-echo-tests`, Worktree `openspider-wt/fix-ai-key-echo-tests`.
- **Geprüfter Endstand:** `52184a9a` (Merge von `fix/ai-key-echo` bis `963c6d27`, KEY-N2 … KEY-N5) mit den Testständen
  `b930a961` und `167c5f76`; letzter Testcommit `74742f0f` (nur Fortschrittsausgabe, nicht mehr gelaufen).
- Baum auf dem Mini: `/Volumes/osbuild/openspider/wt/ai-d03`.

## Urteil

**Abgenommen mit Befunden, mit einer Prüflücke.** Alle Befunde B-1 … B-4 aus dem Stand `7e09dc0b` sind auf dem Endstand
behoben (Tests grün); K4-54 ist an allen drei Laufarten grün. Nicht abgeschlossen ist die Volltextsuche über die
Ausgabewege der App (Exporte, Logs auf `trace`, Diagnosepaket, Command-Antworten über alle Fälle): Der Test lief zweimal
über 12 bzw. 15 Minuten und wurde abgebrochen (Zeitbudget der Sperre). Was dieser Test zusätzlich zeigen sollte, ist
unten unter „Nicht geprüft“ aufgeführt; die Crawl-Datei samt `-wal`/`-shm` ist durch die Lauftests abgedeckt.

## Tests (alle neu, `acceptance_key_echo*`)

| Datei | Inhalt |
|---|---|
| `crates/os-ai/tests/acceptance_key_echo_support/mod.rs` | Echo-Gegenüber auf Loopback (spiegelt den empfangenen Schlüssel, reicht sonst an den ai-mock weiter), Formen, Stellen, Suche |
| `crates/os-ai/tests/acceptance_key_echo_adapters.rs` | K4-102-Matrix je Adapter, Modelllisten/Kontostand, Ollama-URL; Beobachtungen (`#[ignore]`) |
| `crates/os-ai/tests/acceptance_key_echo_run.rs` | K4-54 im Laufrahmen (`run_decisions`), „Fehlgeschlagene erneut anfragen“, 401 beim dritten Request, 403; U-2 (`#[ignore]`) |
| `crates/os-ai/tests/acceptance_key_echo_ollama.rs` | KI-Lauf über Ollama mit `user:pass@` bis in die Crawl-Datei (Zusatz auf Wunsch des Orchestrators) |
| `crates/os-app/tests/acceptance_key_echo_app.rs` | K4-54 in der App (KI-Analyse, Warteschlange während des Crawls, Vorschlagslauf, gemischt, 401 nur für ein Modell); Volltextsuche über die Ausgabewege |

Testschlüssel: `sk-TEST-echo-oa+…`, `sk-TEST-echo-an+…`, `sk-TEST-echo-or+…` (mit `+ / =`, damit die URL-kodierte Form
eine eigene Form ist); Ollama `ollamaTESTuser7Kd:ollamaTESTpass-Zq8Lm4`. Kein Schlüsselbund des Systems, nur
`MemorySecretStore`/Mock-Schlüsselbund, nur Loopback.

Suche „nach K4-102“: jedes 8-Zeichen-Fenster des Schlüssels und seiner URL-kodierten Form (deckt ganz, mit Leerraum,
nach `Bearer`, mehrfach, Teilstücke ≥ 8 ab); Dateien byteweise, ZIP-Inhalte entpackt.

## Matrix (Endstand 52184a9a)

Formen nach K4-102 (18): ganz, Leerraum, `Bearer …`, `Authorization: Bearer …`, URL-kodiert, in einer URL, mehrfach,
Teilstücke 8/9/12 an Anfang/Mitte/Ende, zwei Hälften mit Zeilenumbruch, JSON-`\uXXXX`-Escapes.
Stellen bei HTTP 400, 401, 402, 403, 404, 408, 429, 500, 502, 529: `error.message`, `error.type`, `error.code`
(Anthropic `error.details.error_code`), `request_id`/`id` im Fehlerkörper, Request-ID-Header (`request-id`,
`x-request-id`, `x-generation-id`), andere Header (`www-authenticate`, `x-error`), `Retry-After` als Text, Körper kein
JSON, abgeschnittenes JSON, abgebrochener Körper, HTML-Proxyseite, 1 MB-Körper. Dazu 200 mit kaputtem Inhalt,
Weiterleitungsschleife (`Location` mit Schlüssel), Kontingent (OpenAI 429 `insufficient_quota`, 402), 200 mit
Antwort-`id` ohne Request-ID-Header, Refusal-Text, Stopp-/Abbruchgrund. Geprüft wird alles, was den Adapter verlässt:
`Debug`/`Display` von Ergebnis und Fehler, `ExecutionDetails`, `RequestMeta` der Laufwege (`run_structured`, `decide`),
`Debug` der Adapter und ihrer Sperren.

| Anbieter / Weg | Fälle | Schlüssel gefunden (7e09dc0b) | Schlüssel gefunden (Endstand) |
|---|---|---|---|
| Anthropic Messages (`send`, `execute_detailed`) | 2072 | 0 | 0 |
| OpenRouter Chat Completions | 2072 | 0 | 0 |
| OpenAI Responses (`execute_detailed`, `run_structured`) | 2072 | **54** (B-1, B-3, B-4) | 0 |
| OpenAI Decisions (`execute_detailed`, `decide`) | 2054 | **36** (B-2, B-3) | 0 |
| OpenAI Embeddings | 2036 | 0 | 0 |
| OpenRouter Embeddings | 2036 | 0 | 0 |
| Modelllisten (Anthropic, OpenRouter inkl. `/key`, OpenAI) bei Fehlern | 5780 | 0 | 0 |
| Ollama-URL mit Zugangsdaten: Meldungen (nicht erreichbar, 500, HTML, Schleife, Abbruch, 404) | 7 Szenarien × 7 Wege | 0 | 0 |
| Ollama-Lauf bis in Crawl-Datei (`-wal`/`-shm`, nach Checkpoint), Ergebnis, `Debug` von `RunEnv` | 3 Szenarien | – | 0 |

Ausgabewege, je Endstand:

| Ausgabeweg | Ergebnis | Test |
|---|---|---|
| Statuswerte (`Error: 401 …` maskiert, `••••••••6Qd1`) | ohne Schlüssel | `k4_54_*` (os-ai, App) |
| Crawl-Datei samt `-wal`/`-shm`, vor und nach Checkpoint | ohne Schlüssel | `k4_54_ki_analyse_401_genau_ein_request_je_anbieter`, `k4_54_403_beendet_den_lauf_nicht`, `k4_54_warteschlange_waehrend_des_crawls` |
| `ai.decisionsRun`-Antwort inkl. `notices` | ohne Schlüssel | `k4_54_ki_analyse_ueber_die_app` |
| `ai.suggestRun`-Antwort inkl. `notices` | ohne Schlüssel | `k4_54_vorschlagslauf` |
| Diagnosemeldungen (`os_ai::run::notes`) | ohne Schlüssel | `k4_54_warteschlange_waehrend_des_crawls` |
| `Debug` der Fehlertypen und Adapter | ohne Schlüssel | Adapter-Matrix |
| Exporte `AI:Request Log`, `AI Decisions:All Answers`, `AI Suggestions:All Suggestions`; alle Tabellen `ai%`; Logs `trace`; Einstellungsordner; Diagnosepaket; `ai.costEstimate`/`ai.costBudget`/`ai.accountsList`/`ai.accountsTest`/`api.status` | **nicht abgeschlossen** | `k4_102_kein_ausgabeweg_der_app_enthaelt_den_schluessel` (abgebrochen) |

## K4-54

| Kriterium | 7e09dc0b | Endstand |
|---|---|---|
| KI-Analyse, 22 Einträge, 401 je Anbieter (OpenAI Decisions, OpenAI Responses, Anthropic, OpenRouter): genau 1 Request, 22 × `Error: 401 …`, 1 Protokollzeile, kein `Pending`, Ende `Completed`, Meldung de/en wörtlich, ohne Schlüssel | grün | grün |
| „Fehlgeschlagene erneut anfragen“ (`Selection::Failed`): wieder genau 1 Request | grün | grün |
| 401 erst beim dritten Request: 3 Requests, 2 `Success`, 20 `Error: 401 …` | grün | grün |
| 403 beendet den Lauf nicht (OpenAI, Anthropic, OpenRouter): mehr als 1 Request, keine Ablehnungsmeldung | grün | grün |
| KI-Analyse über die App (`ai.decisionsRun`, `notices`) | – (Testfehler, s. Läufe) | grün (Lauf 3) |
| Warteschlange während des Crawls: 1 Request, 22 × `Error: 401 …` | grün | grün |
| Vorschlagslauf: 1 Request, beide Elemente `Error: 401 …`, `notices` de/en | grün | grün |
| Gemischt: Title über OpenAI (401), Meta über Anthropic läuft weiter | grün | grün |
| 401 nur für ein Modell (`gpt-6-luna`), zweites Modell desselben Anbieters: kein weiterer Request | grün | grün |

## Befunde

Alle vier auf `7e09dc0b` rot, auf dem Endstand grün (vom Bauer mit KEY-N2 behoben). Gemeldet als Zwischenmeldung nach Lauf 1.

- **B-1** OpenAI Responses: Refusal-Text (Ausgabeteil `refusal`) unmaskiert in `ExecutionDetails.refusal_reason` und
  `RequestMeta.refusal_reason` (Spalte `Refusal Reason`). Test `k4_102_openai_responses_gibt_den_schluessel_nie_weiter`,
  Stelle `Refusal`, alle 18 Formen. Erwartet: maskiert (K4-102 „Refusal-Text“). Blockiert 1.1: ja (behoben).
- **B-2** OpenAI Decisions: Refusal-Grund eines Antworteintrags `type: refusal` unmaskiert (`ai_answers`, Refusal Reason).
  Test `k4_102_openai_decisions_gibt_den_schluessel_nie_weiter`, Stelle `Refusal`, 18 Formen. Blockiert 1.1: ja (behoben).
- **B-3** OpenAI Responses und Decisions: ohne Header `x-request-id` wird die Antwort-`id` unmaskiert zur Request-ID
  (`Provider Request ID`). Beide Tests oben, Stelle `BodyId`, 18 Formen. Blockiert 1.1: ja (behoben).
- **B-4** OpenAI Responses: `incomplete_details.reason` bei `status: incomplete` unmaskiert im Laufweg
  (`response incomplete (<grund>)`). Test `k4_102_openai_responses_…`, Stelle `StopReason`, 18 Formen. Blockiert 1.1:
  nein (Code-ähnlicher Text, Weg in Dateien nicht belegt; behoben).

Kein offener Befund auf dem Endstand.

## Beobachtungen außerhalb der Spec (Endstand)

Tests `beobachtung_*` (mit `--ignored`), Log Lauf 2 Phase B.

- **Base64, Schreibweise, Teilstücke < 8, in 7er-Stücke zerlegt:** bei allen vier Chat-Adaptern an allen Fehlerstellen
  unverändert übernommen (z. B. OpenAI Decisions: Base64 36, Schreibweise 68, Teilstück 7 157, zusammengesetzt 55 Fälle).
  Einschätzung: Base64 und veränderte Schreibweise sind bei echten Anbietern unüblich (OpenAI zitiert Präfix und letzte
  Zeichen, nie Base64); 7er-Teilstücke allein sind ohne Kontext wertlos, zusammengesetzte Stücke über Zeilen nur bei einem
  böswilligen Gegenüber realistisch. Kein Handlungsbedarf für 1.1.
- **Regulärer Antworttext des Modells:** in der Adapter-Ausgabe nicht gefunden (nicht schema-konformer Text wird nicht
  übernommen). Laut Orchestrator bewusst nicht maskiert.
- **Modell-ID mit Schlüssel:** auf 7e09dc0b übernommen (Anthropic, OpenRouter, OpenAI); auf dem Endstand verworfen (KEY-N3).
- **Ollama `endpoint_url()`** liefert weiter die URL mit `user:pass@`; der Cache-Schlüssel der Embeddings bereinigt sie
  (`EmbeddingKey::new` → `strip_userinfo`). Kein Ausgabeweg gefunden; nur Hinweis für künftige Aufrufer.
- **Ollama-Fehlertext:** Benutzername allein wird nicht maskiert (nur `user:pass`, Base64 und Kennwort ≥ 8). Nur bei einem
  Proxy, der den Benutzernamen allein zurückgibt; geringe Bedeutung.
- **Laufzeit:** Ein Ollama-Lauf mit 22 Fehlern dauert durch den Schutzschalter (AI-017, 5 Minuten Pause) rund 10 Minuten;
  erwartet, aber für Tests teuer.

## Unklarheiten

- **U-1** K4-102 zählt Modellnamen der Modellliste nicht ausdrücklich auf. Vom Orchestrator geklärt: IDs verwerfen.
- **U-2** K4-54 „genau 1 Request“ nennt keine Zahl gleichzeitiger Anfragen (anders als das Kontingent-Kriterium mit
  „gleichzeitige Anfragen = 1“). Gemessen mit 4 gleichzeitigen Anfragen: **4 Requests**, 4 Protokollzeilen, 22 ×
  `Error: 401 …`, Ende `Completed` (Test `beobachtung_k4_54_mit_vier_gleichzeitigen_anfragen`). Bitte klären, ob das
  Kriterium mit der Standardeinstellung (4) gilt; dann wäre es ein Befund.

## Gegenprobe

- **Rot gegen 7e09dc0b:** `k4_102_openai_responses_…` (54 Fälle) und `k4_102_openai_decisions_…` (36 Fälle), dazu
  `beobachtung_modell_id_in_der_modellliste`.
- **Patch im Baum (nur auf dem Mini, per Umgebungsvariable `KEY_ECHO_GEGENPROBE`, danach per rsync zurückgesetzt, nie
  committet)**, Endstand 52184a9a:
  - `redact_key` gibt den Text unverändert zurück → `k4_102_anthropic_adapter_gibt_den_schluessel_nie_weiter` rot
    (761 von 2072 Fällen).
  - `Rejection::from_failure` liefert `None` → `k4_54_ki_analyse_401_genau_ein_request_je_anbieter` rot (22 statt 1 Request).
  - `userinfo_of` liefert `None` → `ollama_zugangsdaten_der_server_url_erscheinen_in_keiner_meldung` rot.
  - Ohne gesetzte Variable alle drei grün (Schritt `C-ohne-patch-env`).

## Läufe

| Lauf | Zeit (Sperre) | Inhalt | Log |
|---|---|---|---|
| 1 | 06:11:36 – 06:14:21 | 7e09dc0b: fmt grün; clippy rot (Kompilierfehler im App-Test, `column_names`); Adapter-Matrix (B-1 … B-4), Beobachtungen | `/Volumes/osbuild/openspider/key-echo-tests-run1.log` |
| 2 | 06:17:53 – 06:45:52 | A: 7e09dc0b + Tests (`b7787f97`): clippy rot (unbenutztes Feld), K4-54 os-ai grün, App-K4-54 4/5 (1 Testfehler: Zielordner), App-Volltext nach 12 min abgebrochen. B: 52184a9a: fmt und clippy grün, os-ai 8 + 3 grün, Beobachtungen, App-K4-54 4/5 (derselbe Testfehler), App-Volltext abgebrochen. C: Gegenprobe | `/Volumes/osbuild/openspider/key-echo-tests-run2.log` |
| 3 | 06:49:44 – 07:27:10 | 52184a9a + `b930a961`/`167c5f76`: fmt und clippy (`-p os-ai -p os-app --all-targets -D warnings`) grün; Ollama-Lauftest grün (1202 s); `k4_54_ki_analyse_ueber_die_app` grün; App-Volltext nach 15 min abgebrochen | `/Volumes/osbuild/openspider/key-echo-tests-run3.log` |

Sperrzeit zusammen rund 68 Minuten (über dem Rahmen von 60, wegen der Schutzschalter-Pausen im Ollama-Test und des
langsamen App-Volltexttests). Platte zuletzt 133 GB frei.

## Nicht geprüft

- **App-Volltextsuche** (`k4_102_kein_ausgabeweg_der_app_enthaelt_den_schluessel`): Exporte `AI:Request Log`,
  `AI Decisions:All Answers`, `AI Suggestions:All Suggestions`, alle Tabellen `ai%`, Logs auf `trace`, Einstellungsordner,
  Diagnosepaket, `ai.costEstimate`/`ai.costBudget`/`ai.accountsList`/`ai.accountsTest` mit gespiegeltem Schlüssel und
  `api.status` über 144 + 48 + 16 Fälle. Der Test endete in 15 Minuten nicht. Ursache offen (vermutlich Laufzeit je Fall:
  Crawl-Kopie, Lauf, zwei Exporte, Volltextsuche im Debug-Build). Seit `74742f0f` gibt er je Fall die Dauer aus; für einen
  Nachlauf reichen weniger Formen (`APP_FORMS`). Da die Ursachen B-1 … B-4 auf Adapterebene behoben sind und
  Status, Crawl-Datei und Command-Antworten in den K4-54-Tests ohne Schlüssel sind, halte ich das Restrisiko für gering;
  die Exporte und das Diagnosepaket bleiben aber ungeprüft.
- **CLI-Ausgabe** (stdout/stderr eines CLI-Crawls mit KI) und **MCP** (`url_details`, `query_urls`, `sql_query`): nicht
  einzeln geprüft (Aufwand). Beide lesen die Crawl-Datei, deren Inhalt die Lauftests abdecken.
- **Absturzbericht:** im Test nicht erzeugt.
- **Embeddings-Lauf über Ollama** bis in die Crawl-Datei: nur die Bereinigung des Cache-Schlüssels im Code gesehen, kein
  Lauf.
- Der letzte Testcommit `74742f0f` (nur `eprintln!` je Fall) lief nicht mehr durch fmt/clippy.

## Verschlankung 02.12.2026

Auftrag des Orchestrators: Abnahmetests auf eine im Hauptlauf vertretbare Laufzeit bringen (je Testziel < 60 s, alle
zusammen < 3 min auf dem Mini), ohne Kriterien zu streichen, und die Prüflücke „Volltextsuche über alles, was ein Lauf
schreibt“ schließen. Stand: Merge von `int/w6i-1201` (`9dbe5833`, mit KEY-N1 … N5 und dem 1.1-Stand) in
`fix/ai-key-echo-tests` (`a3977a69`, ohne Konflikte); Teststand danach `c432051d`. Kein Produktcode geändert.

### Messung vorher (Stand a3977a69)

Je Test einzeln (`--exact`, `--test-threads=1`, Dauer mit `date` davor/danach inkl. Cargo-Start), Log
`/Volumes/osbuild/openspider/key-echo-tests-mess.log` (Sperre 00:24:32 – 00:33:10).

| Testziel / Test | Dauer | Ursache |
|---|---|---|
| `acceptance_key_echo_adapters` (Ziel, parallel) | 42,7 s | |
| · `k4_102_anthropic_adapter_…` | 32,2 s | rund 2.000 Fälle (18 Formen × Status × Stellen), je Fall 2–3 HTTP-Anfragen; 1-MB-Körper mit Maskierung O(Text × Schlüssel) im Debug-Build |
| · `k4_102_openrouter_adapter_…` | 31,7 s | wie oben |
| · `k4_102_openai_responses_…` | 25,9 s | wie oben |
| · `k4_102_openai_decisions_…` | 24,2 s | wie oben |
| · `k4_102_openai_embeddings_…` | 11,4 s | wie oben (1 Anfrage je Fall) |
| · `k4_102_openrouter_embeddings_…` | 16,6 s | wie oben |
| · `k4_102_modelllisten_und_kontostand_…` | 3,4 s | |
| · `ollama_zugangsdaten_der_server_url_…` | 0,2 s | |
| `acceptance_key_echo_run` (Ziel) | 1,6 s | |
| `acceptance_key_echo_ollama::ollama_lauf_…` | > 120 s (abgebrochen; in der Abnahme 1.202 s) | echte Wartezeit: Schutzschalter AI-017 pausiert nach 10 Fehlern 5 min (zwei Fehlerszenarien × zwei Pausen) |
| `acceptance_key_echo_app` K4-54 (5 Tests) | 12,6 / 6,2 / 0,6 / 0,5 / 0,6 s | ein Crawl je Test |
| `acceptance_key_echo_app::k4_102_kein_ausgabeweg_…` | > 120 s (abgebrochen; in der Abnahme > 900 s) | 144 KI-Läufe mit je einer Crawl-Kopie, zwei Exporten und einer naiven Bytesuche (alle 8-Zeichen-Fenster einzeln über mehrere MB) |

### Vorher → nachher (Stand c432051d, Lauf 6)

| Test | vorher | nachher | was zusammengelegt bzw. geändert wurde | Kriterium, das er weiter deckt |
|---|---|---|---|---|
| `acceptance_key_echo_adapters` (Ziel) | 42,7 s | 19,4 s | Alle 18 Formen nach K4-102 in **einer** Antwort je Codestelle (Trenner ` \| `, JSON-Escapes bleiben Escapes); Header-Stellen und Weiterleitungsziel mit den kopfzeilentauglichen Formen. Statt ~2.000 rund 130 Fälle je Adapter, weiterhin jeder Status (400 … 529), jede Fehlerstelle, 200 kaputt, Weiterleitung, Kontingent, Refusal, Antwort-`id`, Stoppgrund. | K4-102 je Anbieter und Fehlerweg (Formen, Stellen) |
| · `k4_102_modell_id_mit_schluessel_wird_verworfen` (neu, vorher `#[ignore]`-Beobachtung) | – | im Ziel | Unklarheit U-1 vom Orchestrator entschieden (verwerfen) → regulärer Test; alle Formen in Modell-ID und Anzeigename | K4-102/KEY-N3 |
| · `ollama_zugangsdaten_nicht_in_debug_und_proxy_echo` (vorher `#[ignore]`-Beobachtung) | – | im Ziel | Ollama-Zugangsdaten seit KEY-N5 Soll → regulärer Test (`Debug`, Proxy-Echo); `endpoint_url()` nur noch gemeldet | KEY-N5 |
| `acceptance_key_echo_run` | 1,6 s | 3,8 s (inkl. Cargo) | unverändert | K4-54 (1 Request, erneut anfragen, dritter Request, 403) |
| `acceptance_key_echo_ollama` | 1.202 s | 4,6 s | Testkonfiguration des Laufs: Schutzschalter-Schwelle über der Zahl der Einträge (`RunEnv.limits`, nur Test) | Ollama-Lauf bis Crawl-Datei (erfolgreich, 500-Echo, Verbindungsabbruch) |
| `acceptance_key_echo_app` (K4-54) | ~21 s (Summe) | 13,3 s | unverändert; die Volltextsuche in ein eigenes Ziel verschoben | K4-54 App, Warteschlange, Vorschlagslauf, gemischt, ein Modell |
| `acceptance_key_echo_app_ausgabe::k4_102_kein_ausgabeweg_…` (neu, ersetzt den alten App-Volltexttest) | > 900 s | 58,2 s | **ein** gemeinsamer Crawl, je Weg eine Kopie mit gesetzter Aufgabenwahl; je Weg **ein** Lauf mit einer Folge gestörter Antworten (Refusal mit Request-ID-Headern, Antwort-`id` ohne Header, 403, 429 × 6, 500 × 6, 502-HTML × 6, zuletzt 401) statt 36 Einzelläufen; Vorschlagslauf mit kurzer Folge (Refusal, `id`, 403, 401); Bytesuche in einem Durchlauf über eine Fenstertabelle; Dateien nach dem Checkpoint nur die Crawl-Dateien erneut | K4-102-Kriterium „Volltextsuche über Crawl-Datei samt -wal/-shm, Profil, Einstellungsordner, Logs, Exporte, Diagnosepaket“, dazu alle `ai%`-Tabellen inkl. `ai_cache`, CSV **und** XLSX, Command-Antworten, Modelllisten, „Verbinden“ mit gespiegeltem Schlüssel, Ollama-URL |

Alle Ziele zusammen 99,3 s (mit Cargo-Start; Bauzeit nicht eingerechnet), jedes unter 60 s. `#[ignore]` tragen nur noch die
Beobachtungen außerhalb der Spec (`beobachtung_anthropic`, `…_openrouter`, `…_openai_responses`, `…_openai_decisions`;
Base64, Schreibweise, Teilstücke < 8) und U-2 (`beobachtung_k4_54_mit_vier_gleichzeitigen_anfragen`). Kein Test ist
`Benchmark`; kein Kriterium ist entfallen.

### Volltextsuche (Prüflücke geschlossen)

`crates/os-app/tests/acceptance_key_echo_app_ausgabe.rs` (eigener Prozess, damit das Log-Abonnement der App auf `trace`
sicher gesetzt ist; gemeinsame Hilfen in `acceptance_key_echo_app_support/mod.rs`). Gegenüber spiegelt den Schlüssel in
allen Formen nach K4-102 in Fehlertext, Fehlercode, `request-id`/`x-request-id`/`x-generation-id`, `www-authenticate`,
Refusal-Text, Antwort-`id` und als Modell-ID/Anzeigename in den Modelllisten. Durchsucht (Teilstück ≥ 8 und URL-kodiert,
byteweise, ZIP-Inhalte entpackt):

- alle Tabellen `ai%` der fünf Crawl-Dateien (Decisions über OpenAI Decisions, OpenAI Responses, Anthropic, OpenRouter;
  Vorschlagslauf), darunter `ai_requests`, `ai_answers`, `ai_cache`, Vorschläge;
- Crawl-Datei samt `-wal`/`-shm` im laufenden Betrieb und nach Schließen der App und Checkpoint;
- Exporte `AI:Request Log`, `AI Decisions:All Answers`, `AI Suggestions:All Suggestions` als CSV und XLSX;
- Logdateien (6 Dateien, Stufe `trace`), Einstellungsordner, Diagnosepaket (`diag.bundle`);
- Command-Antworten: `ai.decisionsRun`, `ai.suggestRun`, `ai.accountsTest` (401 und 500 mit gespiegeltem Schlüssel,
  Modellliste), `ai.accountsList`, `ai.costEstimate`, `ai.costBudget`, `api.status`, `diag.bundle`; Statuswerte;
- Ollama-URL mit Zugangsdaten: nirgends außer in `settings.toml` (Feld `serverUrl` der Konto-Ansicht ausgenommen).

Ergebnis auf c432051d: **0 Funde** (Lauf 6). **Gegenprobe** (Lauf 4 und 5; `redact_key` per Umgebungsvariable nur im
Baum ausgeschaltet, danach zurückgesetzt): 112 bzw. 118 Funde – Statuswerte, alle betroffenen Spalten (`ai_requests`
`error_message`/`error_code`/`provider_request_id`/`refusal_reason`/`status`, `ai_answers`, `ai_cache.result_json`),
`-wal`, alle Exporte (CSV und XLSX), alle Command-Antworten. Logs und Diagnosepaket enthielten auch ohne Maskierung keinen
Schlüssel: Die App schreibt Anbietertexte nicht dorthin; die Suche dort bleibt als Schutz gegen künftige Log-Zeilen.

Berichtigung zur Abnahme vom 01.12.: Der damalige App-Test rief „Verbinden“ auf bereits verbundenen Konten auf; die App
lehnt das ab (`err-ai-account-state`), es ging also keine Anfrage hinaus. Der neue Test trennt vorher und prüft, dass
die gestörte Anfrage den Gegenüber erreicht.

### Beobachtung (außerhalb des Auftrags)

- **V-1** Vorschlagslauf und Backoff: Mit 429/500/502 und `retry-after: 0` brauchte der Vorschlagslauf für je einen
  Eintrag rund 30 s je Fehlerart (Lauf 4: Phase „vorschlag“ 62 s), die KI-Analyse über denselben Responses-Adapter rund
  0,3 s je Wiederholung. Das deutet darauf hin, dass der Vorschlagslauf `Retry-After` nicht vor den Backoff stellt
  (INTEG-005). Nicht weiter untersucht; der Test nutzt dort die kurze Folge. Bitte an den Bauer bzw. Planer.

### Läufe 02.12.2026 (Baum `/Volumes/osbuild/openspider/wt/ai-d03`, Logs unter `/Volumes/osbuild/openspider/`)

| Lauf | Sperre | Inhalt | Ergebnis | Log |
|---|---|---|---|---|
| Messung | 00:24:32 – 00:33:10 | Stand a3977a69, je Test einzeln | Tabelle oben | `key-echo-tests-mess.log` |
| 1 | 00:33:59 – 00:35:32 | erste Verschlankung | Kompilierfehler (neues Feld), App-Test: „Verbinden“ abgelehnt | `key-echo-tests-schlank.log` |
| 2 | 00:36:14 – 00:44:39 | Korrektur | fmt/clippy grün; App-Volltext 102 s, Logs fehlten im gemeinsamen Prozess | `key-echo-tests-schlank2.log` |
| 3 | 00:46:49 – 00:48:57 | Aufteilung in zwei App-Ziele | Kompilierfehler (Re-Export) | `key-echo-tests-schlank3.log` |
| 4 | 00:51:41 – 01:03:27 | getrennte Ziele, Gegenprobe | 6 Funde = Feld `serverUrl` (ausgenommen, Test berichtigt); Gegenprobe rot (118) | `key-echo-tests-schlank4.log` |
| 5 | 01:05:06 – 01:10:27 | alle Ziele, schnelle Suche, Gegenprobe | alle grün, Volltext 76 s; Gegenprobe rot (112) | `key-echo-tests-schlank5.log` |
| 6 | 01:30:36 – 01:33:47 | Endstand c432051d: fmt, clippy (`-p os-ai -p os-app --all-targets -D warnings`), 5 Ziele | alle grün; 19,4 / 3,8 / 4,6 / 13,3 / 58,2 s | `key-echo-tests-schlank6.log` |

Platte zuletzt 52 GB frei. Nicht mehr geprüft wird nichts, was vorher geprüft wurde; der Volltexttest prüft je Weg nicht
mehr jede Form in einem eigenen Lauf, sondern alle Formen zugleich in einer Folge (die Formen einzeln prüft die
Adaptermatrix in os-ai).

# M4-U03 – Unabhängige Abnahme (Testagent)

Stand: 01.12.2026 · Zweig `ai/u03-tests`, geprüft gegen Bauer-Stand `002aa5c7` (enthält U03-N1 `77f0cae2`, U03-N2 `6e2ea9b1`
und die Spec-Berichtigung K4-99 `1412e936`) · Testagent Claude Opus 5.5 (medium)

Grundlage allein `docs/spec/08-ai.md` (AI-001, AI-005, AI-006, AI-009, AI-010 mit allen Nachträgen inkl. K4-99 in der
berichtigten Fassung vom 01.12.2026), `docs/spec/04-custom-integrations.md` (INTEG-001, INTEG-002, INTEG-160),
`docs/spec/05-ui.md` (UI-004 mit den Nachträgen vom 29.11.2026) und der Paketeintrag `M4-U03` in `docs/plan/M4-packages.json`.
Bauer-Bericht `u03.md` und Bauer-Tests nicht gelesen. Werkzeug (nicht Soll): `ai_accounts_support.rs` (App, Mock,
Mock-Schlüsselbund) und `ai_run_support.rs` (D05: Crawl der KI-Fixture, Öffnen, Einwilligung). Alle Tests gegen `ai-mock`
bzw. einen Echo-Server im Test, nur `sk-TEST-…`-Werte, nie der Schlüsselbund des Systems. K4-100 gehört nicht zu U03 und
wurde nicht geprüft.

## Dateien

| Datei | Inhalt |
|---|---|
| `crates/os-app/tests/acceptance_u03_support/mod.rs` | Echo-Server (hält gesendete Schlüssel fest, kann sie in Fehlern spiegeln), Volltextsuche inkl. ZIP-Inhalte, Preistabellen für Tests, Datumsrechnung |
| `crates/os-app/tests/acceptance_u03_support/secrets.rs` | Ablauf der Geheimnis-Prüfung (Schlüssel hinterlegen, Verbinden in mehreren Antwortformen, Einstellungen, Profil + Export, Diagnosepaket, Log-Stufe `trace`, Suche) |
| `crates/os-app/tests/acceptance_u03_support/run.rs` | KI-Lauf über `ai.decisionsRun` mit dem Schlüsselbund dieser Abnahme, Kostenprotokoll lesen, Voranschlag |
| `crates/os-app/tests/acceptance_u03_accounts.rs` | 17 Tests: Schalter, Einträge, Zustandsautomat, Test-Request, 401/403/500/kaputt, Doppelklick, fehlender Schlüssel, Kontostand, Fähigkeitsmatrix, Schlüssel, Ollama-URL |
| `crates/os-app/tests/acceptance_u03_timeout.rs` | 4 Tests: 30-s-Frist je Anbieter mit angehaltener tokio-Uhr (Testuhr, kein Warten) |
| `crates/os-app/tests/acceptance_u03_env.rs` | 1 Test: Umgebungsvariablen (Leerraum, Vorrang Umgebung > Sitzung > Schlüsselbund, nie in den Schlüsselbund) |
| `crates/os-app/tests/acceptance_u03_secrets.rs` | 1 Test: kein Schlüssel nach OK/401/403/kaputter Antwort |
| `crates/os-app/tests/acceptance_u03_secrets_reflect.rs` | 1 Test: Anbieter spiegelt den Schlüssel zurück |
| `crates/os-app/tests/acceptance_u03_prices.rs` | 7 Tests: Preisdialog auf Command-Ebene (Vorrang, Datei, Neustart, Grenzwerte, 120 Tage, OpenRouter-Spalten) |
| `crates/os-app/tests/acceptance_u03_run.rs` | 2 Tests: N1 im Lauf (ohne Preis → `Skipped (price unknown)`, Nutzerpreis im Protokoll; Sitzungsschlüssel im Lauf; kein Schlüssel in Dateien) |
| `crates/os-app/tests/acceptance_u03_run_reset.rs` | 2 Tests: Voranschlag und Lauf mit Überschreibung, „Preise zurücksetzen“; Hinweis „veraltet“ nur für den verwendeten Preis |
| `crates/os-app/tests/acceptance_u03_estimate.rs` | 1 Test: Hinweis „Preis möglicherweise veraltet“ im Voranschlag |
| `crates/os-app/tests/acceptance_u03_n2.rs` | 1 Test: N2 – Einwilligungsprüfung und Vorschlagsplan sehen den Sitzungsschlüssel |
| `apps/desktop/src/features/ai/settings/accounts/acceptance-u03.test.tsx` | 12 Vitest-Tests: Statustexte, Doppelklick, Maskierung, Kontostand, Matrix, Preistabelle, Modellwahl, „nicht mehr verfügbar“, Schalter, zehn Einträge im Dialog |

## Ergebnis je Kriterium (Stand Lauf r2–r4)

| Kriterium | Test | Ergebnis |
|---|---|---|
| UI-004 [M4] Schalter aus: `ai.accountsList` und jede `action` von `ai.accountsTest` (auch ohne/unbekannte) mit dem Fehler der übrigen KI-Commands; 0 Requests, kein Schreiben/Löschen im Schlüsselbund, keine Preisdatei; Ein/Aus ohne Neustart | `accounts::switch_off_every_command_and_action_fails_like_the_other_ai_commands` | grün |
| UI-004 [M4] Schalter aus: Reiter „Konten“ leer, kein Konten-Command; Dialog „API-Zugriff“ ohne KI-Einträge | vitest „Schalter aus …“, „Dialog API-Zugriff …“ | grün |
| INTEG-001 [M4] / AI-009 Nachtrag 28.11. – vier Anbieter unter „KI“, kein Gemini, Start `Nicht verbunden` | `accounts::the_ki_group_holds_exactly_the_four_1_1_providers_not_connected` | grün |
| INTEG-001 1.1: zehn Einträge im Dialog „API-Zugriff“ (sechs ohne Schalter) | vitest „Dialog API-Zugriff …“ | grün |
| INTEG-001 genau ein Test-Request je Klick, danach Anzahl der Modelle (4/2/8/1) | `accounts::connect_sends_exactly_one_model_list_request_per_click_and_counts_models` | grün |
| INTEG-001 Zustandsautomat über die Commands (nur die erlaubten Übergänge, keine Requests bei unerlaubten) | `accounts::only_the_integ_001_transitions_happen_through_the_commands` | grün |
| INTEG-001 Statustexte der vier Zustände (de) | vitest „zeigt genau einen der vier Zustände …“ | grün |
| INTEG-001 401 → `Fehler: 401 <Meldung>`, 1 Request, kein `/key` | `accounts::http_401_reports_code_and_provider_message_after_one_request` | grün |
| INTEG-001 403 (ungültiger Schlüssel) → `Fehler: 403 <Meldung>`, 1 Request | `accounts::http_403_reports_code_and_provider_message_after_one_request` (Echo-Server) | grün |
| INTEG-001 jedes andere Ergebnis → `Fehler`, 500 und kaputte Antwort je 1 Request | `accounts::server_error_and_broken_answer_still_one_request_per_click` | grün (s. U-2) |
| INTEG-001 30 s → `Fehler: Zeitüberschreitung nach 30 s`, Testuhr, je Anbieter, 1 Request | `timeout::*` (4) | grün (Frist nach Testuhr 30,0 s, nicht 120 s) |
| INTEG-001 zwei schnelle Klicks / Verbinden während eines Tests / Trennen während `Verbinde…` | `accounts::second_click_while_a_test_runs_sends_no_second_request`, vitest „zwei schnelle Klicks …“ | grün |
| AI-009 fehlender Schlüssel → Fehler ohne Request; leerer Schlüsselbund-Eintrag zählt als fehlend | `accounts::connect_without_key_fails_without_request` | grün |
| AI-009 / INTEG-002 Ablage `ai.<anbieter>`, Dienst `OpenSpider`, Klartext ohne Randleerraum, Maskierung `••••••••` + 4, Ändern überschreibt, Entfernen löscht, Leerraum-Eingabe abgelehnt ohne Schreiben | `accounts::save_change_remove_key_with_mask_and_whitespace_rules` | grün |
| INTEG-002 merken an übersteht Neustart, merken aus nicht | `accounts::remember_on_survives_restart_remember_off_does_not` | grün |
| INTEG-002 gesperrter Schlüsselbund: Meldung, Sitzungsschlüssel nutzbar | `accounts::locked_keychain_gives_message_and_session_key` | grün |
| AI-009 Nachtrag 25.11. Vorrang Sitzung > Schlüsselbund am gesendeten Schlüssel | `accounts::session_key_wins_over_keychain_and_reaches_the_test_request` | grün |
| AI-009 Umgebungsvariable mit Leerraum, Variable nur Leerraum → Schlüsselbund, Umgebung > Sitzung > Schlüsselbund, „aus Umgebungsvariable“, nie in den Schlüsselbund, Entfernen lässt Umgebung | `env::environment_keys_whitespace_precedence_and_never_written_to_the_keychain` | grün |
| AI-009 Ollama ohne Schlüssel | `accounts::ollama_has_no_key` | grün |
| AI-009 / INTEG-002 Anzeige maskiert, „aus Umgebungsvariable“, Klartext verschwindet nach Speichern aus dem DOM | vitest „maskiert …“ | grün |
| **Geheimnisse** nach OK/401/403/kaputter Antwort: kein Schlüssel in Antworten, Fehlern, `Debug`, Log (`trace`), Einstellungen, Profil, Profil-Export, Diagnosepaket (ZIP entpackt) | `secrets::no_key_anywhere_after_ok_401_403_and_broken_answers` | grün |
| **Geheimnisse** nach 30-s-Zeitüberschreitung (Antwort, `Debug`) | `timeout::*` | grün |
| **Geheimnisse** wenn der Anbieter den Schlüssel zurückspiegelt | `secrets_reflect::no_key_anywhere_when_the_provider_reflects_it` | **rot – B-1** |
| AI-005 [M4] Kontostand `Limit Remaining 5.80`, `Limit Reset monthly`, „unbegrenzt“; `/key` zählt nicht als Test-Request; nur OpenRouter; nicht ohne Verbindung | `accounts::openrouter_balance_shows_limit_remaining_directly_and_unlimited`, vitest „Kontostand“ | grün |
| AI-005 Fehler bei `/key` ändert den Verbindungsstatus nicht | `secrets_reflect` (Zusicherung im Ablauf) | grün |
| AI-005 Preisspalten (`1.00`, `Per Request $ 0.0010`, `Per Image $ 0.0020`), `Long Context From 1000` für M-LC, Kontext | `prices::openrouter_price_columns_and_long_context_from` | grün |
| AI-005 Modellwahl: Spalten, `Long Context From`, ohne Structured Output ausgegraut mit Hinweis | vitest „Spalten Model, Context …“ | grün |
| AI-001 [M4] Fähigkeitsmatrix aus den Quellen (Anthropic `capabilities`, OpenRouter `supported_parameters` + Prices via API, OpenAI Katalog inkl. Decisions, Ollama Local/Embeddings) | `accounts::capability_matrix_reflects_the_sources`, vitest „Fähigkeitsmatrix“ | grün |
| AI-006 [M4] / INTEG-160 Server-URL: Standard, mit Schrägstrich am Ende, unerreichbar → `Server nicht erreichbar (<URL>)`, ohne Schema nicht übernommen, übersteht Neustart, `null` = Standard | `accounts::ollama_server_url_default_custom_trailing_slash_unreachable_and_no_scheme`, vitest „Ollama ohne Server“ | grün |
| AI-010 Überschreibung vor Tabelle (nur ihr Endpunkt) und vor API; „Preise zurücksetzen“ entfernt | `prices::user_override_wins_over_table_and_api_and_reset_removes_it` | grün |
| AI-010 K4-99 Datei `ai-price-overrides.json` im Einstellungsordner, ohne Schlüssel, Neustart, Zurücksetzen leert | `prices::overrides_file_in_settings_dir_survives_restart_and_reset_empties_it` | grün |
| AI-010 Grenzfälle 0 / negativ / sehr groß / Komma / Text | `prices::price_inputs_zero_negative_huge_comma_and_text` | grün (s. U-4) |
| AI-010 Zurücksetzen ohne Überschreibung | `prices::reset_without_overrides_is_harmless` | grün |
| AI-010 Modell ohne Preis „Preis unbekannt“, wählbar, Nutzerpreis, Entfernen | `prices::model_without_price_is_unknown_until_a_user_price_is_entered`, vitest „Preistabelle …“ | grün |
| AI-010 120-Tage-Grenze (genau 120 nicht, 121 veraltet; Nutzerpreis nie) in der Preistabelle | `prices::stale_price_boundary_is_more_than_120_days` | grün |
| AI-010 Hinweis „Preis möglicherweise veraltet“ im Voranschlag (verwendeter Preis veraltet / überschrieben) | `estimate::estimate_marks_a_stale_table_price_and_not_an_overridden_one` | grün |
| AI-010 Hinweis nur für den **verwendeten** Preis (nicht von einem anderen Endpunkt desselben Modells) | `run_reset::stale_hint_only_for_the_price_actually_used` | **rot – B-2** |
| AI-010 K4-99 (berichtigt) ohne Preis → 0 Requests, 22 × `Skipped (price unknown)`; nach Preiseingabe neue Crawl-Datei derselben Installation, Kosten = eingegebener Preis, `Price Source = user` | `run::without_price_entries_are_skipped_after_entering_a_price_the_run_uses_it` | grün (N1) |
| AI-010 K4-99 Voranschlag und Lauf mit Überschreibung; nach „Preise zurücksetzen“ wieder Tabellenpreis (Voranschlag gleich dem vorherigen, Protokoll `table`) | `run_reset::estimate_and_run_use_the_override_and_return_to_the_table_after_reset` | grün (N1) |
| AI-009 Sitzungsschlüssel erreicht den Lauf; kein Schlüssel in irgendeiner Datei (Crawl-Datei, Einstellungen, Log) nach dem Lauf | `run::session_key_reaches_the_run_and_no_key_is_in_any_file_afterwards` | grün (N1) |
| AI-009 N2 Sitzungsschlüssel in Einwilligungsprüfung und Vorschlagsplan (Gleichwertigkeit mit Schlüsselbund, trennscharf gegen „kein Schlüssel“) | `n2::consent_check_and_suggestion_plan_see_the_session_key` | grün (N2) |
| AI-010 / INTEG-160 „Modell <name> ist beim Anbieter nicht mehr verfügbar“, ohne Live-Liste keine Meldung | vitest „gewähltes Modell fehlt …“ | grün |

## Befunde

**B-1 (Geheimnisse, AI-009/INTEG-002): Ein vom Anbieter zurückgespiegelter Schlüssel steht im Klartext in Command-Antworten.**
Roter Test: `acceptance_u03_secrets_reflect::no_key_anywhere_when_the_provider_reflects_it`.
Erwartet: Der hinterlegte Schlüssel erscheint in keiner Command-Antwort und keiner Fehlermeldung (Auftrag; AI-009 „Kein
Schlüssel erscheint in …“). Tatsächlich: 16 Fundstellen – bei 401/403 mit gespiegeltem Schlüssel enthält
`accounts[].error.message` von `ai.accountsTest`/`ai.accountsList` den vollen Schlüssel
(`"Incorrect API key provided: sk-TEST-U03-SECRET-anthropic-Zq7"`, alle drei Schlüssel-Anbieter), ebenso
`accounts[].balance.error` bei einem Fehler von OpenRouter `/key` (`"401 Incorrect API key provided: …"`). Die Oberfläche zeigt
den Text als `Fehler: 401 …` an. In Dateien, Log (`trace`), Profil und Diagnosepaket fand die Suche nichts. Ursache nach dem
Code: `failure_error`/`error_text` in `crates/os-app/src/commands/ai_accounts.rs` übernehmen die Anbietermeldung ungefiltert;
Abhilfe wäre, den verwendeten Schlüssel (und seine Teilstücke ab einer Mindestlänge) vor der Übernahme zu ersetzen.

**B-2 (AI-010, K4-59 (a) Teil 4): Der Hinweis „Preis möglicherweise veraltet“ im Voranschlag hängt am Modellnamen, nicht am
verwendeten Preis.** Roter Test: `acceptance_u03_run_reset::stale_hint_only_for_the_price_actually_used`.
Erwartet (AI-010: „Ist `verified_at` eines **verwendeten** Tabellenpreises älter als 120 Tage …“; Preisschlüssel ist das
Tripel): Für die Aufgabe `decision` mit frischem Eintrag (openai, gpt-6-luna, `decisions`) kein Hinweis. Tatsächlich:
`priceStale: true`, weil der Eintrag (openai, gpt-6-luna, `responses`) 121 Tage alt ist. Im Lauf r2 trug dieselbe Zeile den
Hinweis auch, nachdem für `decisions` ein Nutzerpreis eingegeben war. Ursache nach dem Code: `stale_models` liefert nur
Modell-IDs, `mark_stale_prices` vergleicht nur `row.model`.

## Beobachtungen außerhalb des Pakets

- **O-1:** Der erste `ai.costEstimate` einer frisch gestarteten App liefert keine KI-Zeilen; der zweite schon. `cost_estimate`
  sammelt die Schätzer, bevor `window_snapshot` sie über `ai_run::ensure_registered` anmeldet (`ai_cost.rs`, U01/D05). Meine
  Tests rufen den Voranschlag deshalb zweimal auf. Kein U03-Befund; dem Besitzer von `ai_cost.rs` melden.
- K4-100 (erneuter Start nimmt `Skipped (price unknown)` wieder auf) nicht geprüft (Paket D02b).

## Unklarheiten

- **U-1:** OpenRouter-Szenario `403-guardrail` beim Verbinden ergibt `Fehler: 403 Quota exceeded` statt der Anbietermeldung
  („Guardrail budget“). INTEG-001 regelt den Text nur für ungültige Schlüssel; ob die Kontingent-Klassifizierung aus AI-005 im
  Verbindungstest die Anbietermeldung ersetzen darf, sagt die Spec nicht. Der 403-Test prüft deshalb den Fall „ungültiger
  Schlüssel“ über den Echo-Server.
- **U-2:** HTTP 200 mit kaputtem Körper beim Verbindungstest: INTEG-001 setzt `Verbunden` bei jedem 2xx; ob eine nicht
  lesbare Modellliste trotzdem `Verbunden (0 Modelle)` sein soll, ist offen. Geprüft nur: genau einer der Zustände, ein Request,
  kein Schlüssel.
- **U-3:** Ollama-URL ohne Schema (`localhost:11434`): Spec legt nicht fest, ob abgelehnt oder ergänzt wird. Der Test akzeptiert
  Ablehnung ohne Speichern oder eine gespeicherte http(s)-URL; gebaut ist die Ablehnung.
- **U-4:** Preis mit Komma (`0,5`): UI-121 regelt nur die Anzeige. Der Test akzeptiert Ablehnung oder den Wert 0,5, nie eine
  Verfälschung. Sehr große Werte: akzeptiert Ablehnung als Eingabefehler oder exakte Übernahme, kein interner Fehler.
- **U-5:** K4-99 „Modell ohne Tabellenpreis“ ist für OpenAI-Modelle nicht darstellbar, weil deren Fähigkeiten im selben
  Katalogeintrag stehen wie der Preis (AI-001/AI-010); ohne Eintrag endet der Lauf mit `Skipped (no capable model)`. Geprüft
  wurde das Kriterium deshalb mit dem Anthropic-Modell `mock-claude-b` aus der Live-Liste (Fähigkeiten live, kein Tabellenpreis).

## Gegenprobe

Kurzzeitiger lokaler Patch auf dem Mini in `crates/os-app/src/commands/ai_accounts.rs` (nicht committet, danach aus der
Sicherung zurückgeschrieben und per rsync bestätigt):

| Patch | Test | Ergebnis mit Patch |
|---|---|---|
| G1: `saveKey` schreibt `tracing::info!("saveKey {key}")` | `acceptance_u03_secrets` | rot – 6 Fundstellen: `logs/openspider.log` und `u03-diag.zip!logs/openspider.log`, je Anbieter |
| G2: Anthropic-Verbinden lädt die Modellliste zweimal | `acceptance_u03_accounts connect_sends_exactly_one…` | rot – `anthropic: genau ein Test-Request`, left 2, right 1 |

Ohne Patch sind beide grün (Läufe r2/r4).

## Läufe (Mini, `wt/ai-d03`, unter `heavy.lock`)

| Lauf | Inhalt | Ergebnis |
|---|---|---|
| r1 (03:42–03:44, nach ~2 h Wartezeit) | fmt, clippy, alle Ziele, typecheck, vitest | Kompilierfehler im Hilfsmodul behoben (zip 9: `name()` ist `Result`), rustfmt nachgezogen; accounts 15/17, timeout 4/4, env 1/1, secrets 1/1, reflect 0/1 (B-1), prices 7/7; run/reset/estimate/n2 rot wegen Fixture-Fehlern (Fähigkeiten im OpenAI-Katalog, Bezug-Command, Testpreis) |
| r2 (03:57–03:59) | fmt, clippy, alle Ziele, typecheck, vitest, Gegenprobe | fmt grün; accounts 17/17, timeout 4/4, env 1/1, secrets 1/1, reflect 0/1 (B-1), prices 7/7; typecheck grün; vitest 12/12; Gegenprobe G1/G2 rot wie erwartet |
| r3 (03:59–04:01) | fmt, clippy, run, run_reset, estimate, n2 | run 2/2, run_reset 1/2 (B-2), estimate 1/1, n2 1/1 |
| r4 (04:01) | fmt, clippy `-p os-app --all-targets -D warnings`, accounts | fmt rc 0, clippy rc 0, accounts 17/17 |

Summe: 37 Rust-Tests (35 grün, 2 rot = B-1, B-2), 12 Vitest-Tests grün. Sperrzeit zusammen rund 8 Minuten. Keine Tests mit
gemessener Dauer gegen eine Grenze; die 30 s laufen über die angehaltene tokio-Uhr.

## Nicht geprüft

- Playwright-E2E (eigene `u03-*.spec.ts`): weggelassen zugunsten der Command- und Vitest-Ebene und der knappen Sperrzeit;
  axe (critical/serious) und die englischen Texte daher nicht geprüft.
- INTEG-001 „paralleler Crawl wird bei 401 nicht unterbrochen“ und „überlappende Anfragen verschiedener Integrationen“: nicht im
  Umfang der Konten-Commands geprüft.
- INTEG-007: betrifft die API-Warteschlange, nicht die Konto-Commands; nicht geprüft.
- Absturzberichte und Crawl-Exporte auf Schlüssel: nur Crawl-Datei, Einstellungsordner, Log, Profil, Profil-Export und
  Diagnosepaket durchsucht.
- Ollama am echten Standardport `http://localhost:11434`: nur die Anzeige des Standards; „nicht erreichbar“ gegen einen
  geschlossenen Port mit der eingestellten URL.

# K4-19 Schalter „KI“ – Bericht

Zweig `ai/ki-schalter` (Basis `origin/main` 9d006193 + Spec-Commit a52a47be). Soll: `docs/spec/05-ui.md` UI-004, Nachtrag 01.12.2026 (K4-19). Stand: **gezielte Läufe grün bis auf einen gemeldeten Bestandstest; voller Durchgang noch nicht gelaufen (angekündigt, wartet auf Zuweisung).**

## 1. Stellen, an denen der Standard ausgewertet wird

Eine Quelle der Wahrheit: `AiAppSettings::SWITCH_DEFAULT = true` in `crates/os-model/src/config/ai.rs`, verwendet in `impl Default for AiAppSettings`. Weil `AiAppSettings` `#[serde(default)]` trägt, gilt derselbe Wert für Dateien ohne den Schlüssel (1.0.x). Der interne Name `ai_app.preview_enabled` / `aiApp.previewEnabled` bleibt.

Alle Leser gehen über `AppSettings::load` / `AppSettings::default` bzw. den Einstellungsspeicher der App und damit über diese eine Quelle:

| Ausgabeweg | Fundstelle | Wie gelesen |
|---|---|---|
| App (Kern, alle Commands) | `crates/os-app/src/commands/ai_preview.rs` `switch()` → `App::settings_snapshot()` (`settings_store.rs`, `SettingsStore::open`) | Datei bzw. `AppSettings::default()` |
| App, eingebetteter MCP-Server | `crates/os-app/src/mcp/mod.rs:68`, `:81` | `settings_snapshot()`; App beendet → aus |
| CLI | `crates/os-cli/src/registry.rs` `preview()`/`preview_in()`; Aufrufer `plan.rs:430`, `exec.rs:413/530/1203`, `segment_workbook.rs:23`, `run_task.rs:130/1046`, `mail.rs:8/67`, `help.rs` | `AppSettings::load`; fehlende Datei → Standard (an) |
| CLI/MCP-KI-Warteschlange | `crates/os-ai/src/run/mod.rs:67` `standalone_queue` | `AppSettings::load` |
| MCP `openspider-mcp` | `crates/os-mcp/src/cli.rs:79/86/121` | `AppSettings::load` |
| Benachrichtigung (Vergleich) | `crates/os-analyze/src/compare/change/notification.rs:127` | `AppSettings::load` |
| Frontend | `apps/desktop/src/features/ai/preview.ts` `aiPreviewOn` | zeigt nur, was `settings.get` liefert |

Abweichungen, nicht geändert (fremder Produktcode), zur Entscheidung gemeldet:
- **Unlesbare `settings.toml` → aus** (bei fehlender Datei korrekt „an“): `os-cli/src/registry.rs:164` (`unwrap_or(OFF)`), `os-cli/src/exec.rs:413` (`is_ok_and`), `os-cli/src/mail.rs:8/67`, `os-mcp/src/cli.rs:124`, `os-ai/src/run/mod.rs:67` (`.ok()?`), `os-analyze/src/compare/change/notification.rs:128`. Die App dagegen verschiebt eine kaputte Datei nach `settings.toml.broken` und startet mit Standardwerten – also jetzt **an**. Vorher waren beide „aus“; jetzt unterscheiden sich App und CLI/MCP bei kaputter Datei. Die Spec sagt dazu nichts.
- **`PreviewSwitch` leitet `Default` ab (= aus)**: `crates/os-ai/src/preview.rs:10`. Im Produktcode nirgends benutzt (nur `acceptance_f01_preview.rs:157`). Vorschlag: `Default` entfernen oder an `AiAppSettings::SWITCH_DEFAULT` koppeln.
- Frontend `aiPreviewOn`: fehlt `aiApp` im DTO (ältere Kerne, Mock-Kern der Tests), gilt „aus“. Das ist kein zweiter Produktstandard, weil der Kern `aiApp` immer liefert; belassen.
- Veraltete Doku-Kommentare „Standard aus“ in fremden Dateien: `crates/os-app/src/dto/app.rs:221` (erzeugt `apps/desktop/src/ipc/gen/AiAppSettingsDto.ts:9`), `crates/os-ai/src/preview.rs:1-3`, `crates/os-mcp/src/tools/mod.rs:39`, `crates/os-model/src/config.rs` (AnalysisConfig). Nicht geändert.
- `crates/os-cli/src/run_task.rs:130` liest den Schalter über den globalen Datenordner (`registry::preview()`), nicht über `ctx.paths` wie Zeile 1046. Bei geplanten Läufen mit eigenem Home kann die Zeitreihe deshalb einem anderen Schalter folgen. Nicht geändert.

## 2. Geänderte sichtbare Texte (alt → neu)

| Schlüssel | de | en |
|---|---|---|
| `ai-preview-switch` | „KI (Vorschau)“ → „KI“ | „AI (preview)“ → „AI“ |
| `ai-preview-note` | „Blendet die KI-Funktionen als Vorschau ein. …“ → „Blendet die KI-Funktionen ein. …“ | „Shows the AI features as a preview. …“ → „Shows the AI features. …“ |
| `ai-search-preview-off` | „KI (Vorschau) ist ausgeschaltet.“ → „KI ist ausgeschaltet.“ | „AI (preview) is switched off.“ → „AI is switched off.“ |
| `ai-run-preview-off` | „Der Schalter „KI (Vorschau)“ ist aus.“ → „Der Schalter „KI“ ist aus.“ | „The "AI (Preview)" switch is off.“ → „The "AI" switch is off.“ |
| `ai-q-preview-off` | wie `ai-run-preview-off` | wie `ai-run-preview-off` |

Nicht geändert, zur Entscheidung (kein „(Vorschau)“, aber das Wort „Vorschau“ als Produktstatus):
- `ai-placeholder-note`: de „Diese KI-Funktion ist Teil der Vorschau und folgt in einer späteren Version.“ / en „…part of the preview…“.
- `ai-settings-accounts-later`: de „…folgen in einer späteren Version der Vorschau.“ / en „…of the preview.“

Weitere Feststellungen:
- CLI-Hilfetexte und Fehlermeldungen der CLI/MCP enthalten den alten Namen nicht. Gefunden habe ich nur `os-ai/src/tasks/suggest/run.rs:274` („AI preview switch is off“, `Display` von `RunError::PreviewOff`). In der App wird er auf `err-ai-preview-off` abgebildet und ist dort nicht sichtbar; ob er in der CLI erscheint, habe ich nicht geprüft. Nicht geändert.
- Das Plugin-README (`integrations/`) nennt den alten Namen nicht. Nur ein Kommentar in `integrations/scripts/validate.mjs:20` nennt ihn; nicht geändert.
- Die visuellen Baselines (`apps/desktop/e2e/visual/baselines`, Szene `settings`) zeigen die Seite Allgemein mit dem alten Text. Die visuelle Suite gehört nicht zum Hauptlauf; die Baselines müssen bei Bedarf neu erzeugt werden.

## 3. Kriterium → Test → Ergebnis

Alle neuen Tests tragen `// spec: UI-004 [M4]`.

| Kriterium (Nachtrag K4-19) | Test | Ergebnis |
|---|---|---|
| 1 Neue Installation: Schalter an, vier KI-Tabs, KI-Einstellungen | `os-app` `tests/ki_schalter_k4_19.rs::a_new_installation_has_the_switch_on_and_lists_the_four_ai_tabs`; `src/commands/ai_preview.rs::a_new_installation_shows_the_four_ai_tabs`; Vitest `features/ai/preview-k4-19.test.tsx` („eine neue Installation …“); Playwright `e2e/acceptance/k4-19-ai-switch.spec.ts` (Test 1); `e2e/acceptance/f02-ai-switch.spec.ts` („switch on (default) …“) | grün (run2; Vitest run1; Playwright Test 1 grün in run2, WebKit + Chromium) |
| 1 Sicherheitsnetz: frische Installation + Crawl, 0 Requests, keine Kosten | `os-app` `…::a_fresh_installation_crawl_with_the_standard_profile_sends_no_ai_request`; `os-cli` `tests/ki_schalter_k4_19.rs::a_fresh_installation_crawl_sends_no_ai_request`; Playwright `k4-19-ai-switch.spec.ts` (Test 2) | Rust grün (run2); Playwright grün (run3) |
| Sicherheitsnetz: aktive Fragen ohne Schlüssel | `os-app` `…::active_questions_without_a_key_send_no_ai_request`; `os-cli` `…::active_questions_without_a_key_send_no_ai_request`; Playwright Test 2 (zweiter Crawl) | Rust grün (run2); Playwright grün (run3) |
| Sicherheitsnetz: Schlüssel ohne Einwilligung | `os-app` `…::a_key_without_consent_sends_no_ai_request`; `os-cli` `…::a_key_without_consent_sends_no_ai_request` | grün (run2) |
| Gegenprobe Wächter (Schlüssel + Einwilligung erreichen den Mock) | `os-app`/`os-cli` `…::with_key_and_consent_the_same_setup_reaches_the_mock` | grün (run2) |
| 2 1.0.x-Datei ohne Schlüssel → an; gespeichertes „aus“ → aus | `os-model` `config::ai::tests::a_1_0_settings_file_without_the_key_turns_the_switch_on_and_a_stored_off_stays_off`; `os-app` `…::a_1_0_settings_file_turns_the_switch_on_and_a_stored_off_stays_off`; Vitest „ein gespeichertes aus bleibt aus“ | grün |
| 3 Beschriftung „KI“/„AI“, kein „(Vorschau)/(Preview)“ | Vitest `preview-k4-19.test.tsx` (alle `*.ftl` und gerenderte Seite Allgemein); Playwright Test 1 | grün |
| 4 CLI und MCP folgen derselben Einstellung und demselben Standard | `os-cli` `…::the_cli_follows_the_switch_default_and_a_stored_off`; `os-cli` `registry::preview_tests::the_switch_is_read_from_the_app_settings_and_defaults_to_on`; `os-mcp` `tests/ki_schalter_k4_19.rs::openspider_mcp_follows_the_switch_default_and_a_stored_off`; `os-mcp` `acceptance_f02_ai_switch.rs::switch_on_by_default_lists_the_four_ai_tools_with_cost_allowed` | grün (run2) |

Netzwerk-Wächter:
- Rust: Alle vier Anbieter zeigen in `settings.toml` (ohne den Schlüssel des Schalters) auf den ai-mock; geprüft wird das Mock-Log (ohne Steueraufrufe), die Kostensumme in `ai_requests` und das Budget (0/0/0). In der App wird zusätzlich abgewartet, bis jeder Eintrag der Frage entschieden ist (kein `Pending`, kein `Success`/`Refusal`).
- Playwright: lokaler HTTP-Server je Worker, erreicht über `OPENSPIDER_API_BASE_<ANBIETER>` (INTEG-019, nur in Test-Builds wirksam). Ein Schlüssel lässt sich in der Oberfläche nicht ohne Schlüsselbund setzen; Fall 3 (Schlüssel ohne Einwilligung) prüfen deshalb nur App-Kern und CLI.

## 4. Umgestellte Bestandstests

**Gruppe A – Testumgebungen setzen „aus“** (Testhilfen, Erwartungen unverändert):
- App/Bridge (zentral): `AppConfig::new` (laut Doku „Konstruktor für Tests und die Bridge“) erhält `ai_switch_if_unset: Some(false)`. `from_env` (Produkt) setzt `None`. `SettingsStore::open_with` wendet den Wert nur an, solange `settings.toml` den Schlüssel nicht nennt, auch bei `reload`, und schreibt nichts. `AppConfig::with_setting_ai_default()` schaltet die Testumgebung ab (neue Installation). Dateien: `crates/os-app/src/runtime/mod.rs`, `crates/os-app/src/settings_store.rs` (dazu Hilfe `AiAppSettings::switch_stored_in` in `os-model`).
- Bridge: neue Option `--ai-default` (`crates/os-app/src/bin/os-app-bridge.rs`).
- CLI: `crates/os-cli/tests/common/mod.rs` (`Env::new`), `crates/os-cli/src/plan.rs` (Testhilfe `paths()`), `crates/os-cli/src/registry.rs` `preview()` mit `cfg!(test)` → aus (die Unit-Tests lasen bisher die Einstellungen des Rechners), `tests/run_task_inproc.rs` (`Fixture::new`), `tests/b4_startfix_mail.rs` (Planner).
- MCP: `seed_ai_off` in `tests/tools_process.rs`, `server_process.rs`, `m2_process.rs`, `acceptance_k11_mcp.rs`, `acceptance_resume.rs`.
- os-ai: `tests/provider_matrix.rs::preview_switch_off_sends_no_request_to_any_provider` setzt „aus“ ausdrücklich, statt den Standard zu nehmen.
- Playwright: `e2e/support/bridge.ts` (`aiDefault`), `e2e/fixtures/app.ts` (Option `aiDefault`), `e2e/alpha/support.ts` (`seedAiSwitchOff` für Alpha-Home und jede CLI-Ausführung, Option `aiDefault`), `e2e/alpha/fixture.ts` (Option `alphaAiDefault`).
- Vitest: Der Mock-Kern liefert kein `aiApp` und ist damit schon „aus“. Dazu ein Kommentar in `src/ipc/transport/mock.ts`; das Verhalten ist unverändert.

**Gruppe B – Tests des Standards selbst** (altes Soll → neues Soll):

| Test | alt | neu |
|---|---|---|
| `os-model` `config::ai::tests::preview_switch_defaults_off_and_roundtrips_in_app_settings` → `…_defaults_on_…` | Standard aus, 1.0-Datei aus | Standard an, 1.0-Datei an, gespeichertes „aus“ bleibt |
| `os-model` `acceptance_f01_ai_config::legacy_settings_without_ai_section_load_with_preview_off` → `…_with_preview_on` | ohne `[ai_app]` bzw. ohne Datei aus | an |
| `os-model` `acceptance_f01_ai_config::ai_app_settings_defaults_follow_the_spec` | `!preview_enabled` | `preview_enabled` |
| `os-ai` `acceptance_f01_preview::preview_switch_is_off_by_default` → `…_is_on_by_default` | Einstellung Standard aus | Standard an, gespeichertes aus → aus (Zeile `PreviewSwitch::default()` = aus unverändert, siehe 1) |
| `os-ai` `acceptance_f01_preview::profile_fixture_with_ai_tasks_is_restricted_under_default_settings` | Standardeinstellungen schränken den Lauf ein | Standard: Lauf unverändert; gespeichertes aus: eingeschränkt |
| `os-mcp` `tools::tests::ai_tools_are_offered_only_with_the_preview_switch_on` (letzte Zusicherung) | `from_settings(default) == OFF` | `== ON` |
| `os-mcp` `acceptance_f02_ai_switch::switch_off_by_default_hides_…` → `switch_on_by_default_lists_…` | ohne Datei keine KI-Werkzeuge | ohne Datei alle vier |
| `os-cli` `registry::preview_tests::the_switch_is_read_from_the_app_settings_and_defaults_to_off` → `…_to_on` | leerer Ordner aus | leer an, 1.0.x an, gespeichertes aus → aus |
| `os-app` `acceptance_f02_ai_ipc::preview_switch_is_off_by_default_over_ipc` → `…_is_on_by_default_over_ipc` | `false` | `true` (App mit `with_setting_ai_default`) |
| Playwright `f02-ai-switch.spec.ts` „switch off (default): settings have no AI section, … off on General“ → „switch on (default): settings have the AI section, … on“ | aus, kein Abschnitt, keine `ai.*`-Commands | Bridge mit `aiDefault`: an, Abschnitt KI/AI da; die Zusicherung „keine `ai.*`-Commands“ entfällt |

**Gruppe C – Beschriftung:**
- Vitest `features/ai/preview.test.tsx` „steht auf der Seite Allgemein …“: Name „KI (Vorschau)“ → „KI“ und „AI (preview)“ → „AI“.
- Playwright `e2e/ai/preview.spec.ts`: Schalter „AI (preview)“ → „AI“ (`exact`). Der Klick auf die Beschriftung ist jetzt auf das Panel „General“ eingegrenzt, weil der Abschnitt ebenfalls „AI“ heißt.
- Playwright `f02-ai-switch.spec.ts`: `SWITCH` `/^(KI \(Vorschau\)|AI \(preview\))$/` → `/^(KI|AI)$/`. Der Klick in `setSwitch` ist aus demselben Grund auf das Panel „Allgemein/General“ eingegrenzt.

Unverändert, weil weiterhin gültig: Die übrigen Tests „Schalter aus“ (z. B. `f02-ai-switch.spec.ts` „switch off (default): no AI tabs …“, `os-cli` `acceptance_f02_ai_switch::switch_off_lists_contain_no_ai_entries` mit `Env::new()`, `ai_preview.rs::catalog_tabs_follow_the_switch_…`) prüfen jetzt „aus“ über die Testumgebung statt über den Standard. Ihre Titel oder Kommentare „(default)/Standard“ sind dadurch ungenau, wurden aber nicht umbenannt.

## 5. Sonderfälle / rot ohne Freigabe

- **`os-app` `tests/settings_store.rs::external_changes_are_picked_up_by_reload` (rot, nicht angepasst).** Der Test speichert `AppSettings::default()` (jetzt mit `preview_enabled = true`) in eine App, die in der Testumgebung mit „aus“ gestartet ist. `reload` meldet deshalb `ai_app.preview_enabled` zusätzlich zu `appearance.zoom_pct`. Möglichkeiten: (a) im Test `s.ai_app.preview_enabled = false` setzen (Testumgebung), (b) Erwartung um den Schlüssel erweitern. Bitte entscheiden.
- Weitere Tests, die `AppSettings::default()` selbst speichern und dann CLI/MCP/App ohne Schalter erwarten, kann erst der volle Durchgang zeigen. Vorsorglich geändert: Gruppe A. Nicht angefasst, weil nach Durchsicht nicht schalterabhängig: `os-cli` `check_update.rs`, `m2_l02_api.rs`, `m2_l02_drive.rs`, `auth_profiles.rs`, `os-app` `cmd_mail_lifecycle.rs`, `os-mcp` `tools_m03.rs`, `m2_process.rs:222`.
- Skripte außerhalb der Tests mit frischem `OPENSPIDER_HOME` laufen jetzt mit Schalter an: `scripts/smoke/installed.py`, `scripts/gate/cli_e2e.sh`, `scripts/q03/cli-run.py`, `scripts/release/archive-compat-fixture.mjs`. Ob ihre Erwartungen KI-frei sind, ist nicht geprüft.
- `integrations/scripts/validate.mjs` beschreibt den Werkzeug-Standard als „ohne KI-Werkzeuge“. Das stimmt weiter, aber jetzt wegen der Klasse `cost`, nicht wegen des Schalters.
- Spec-Unklarheit: „frische Installation“ mit Netzwerk-Wächter verlangt Endpunkte auf dem Mock. In den Tests stehen sie in `settings.toml` bzw. in der Umgebung, ohne den Schalter-Schlüssel; der leere Ordner ist damit für den Schalter, nicht für die Datei nachgebildet.

## 6. Fremde Dateien (K2-92)

Produktcode außerhalb der freigegebenen Liste, nur als Testhilfe bzw. für den Testschalter:
- `crates/os-app/src/runtime/mod.rs` (Feld `ai_switch_if_unset`, `with_setting_ai_default`), `crates/os-app/src/settings_store.rs` (`open_with`, Anwendung bei `reload`, Unit-Test). Im Produkt (`from_env`) wirkungslos.
- `crates/os-app/src/bin/os-app-bridge.rs` (E2E-Bridge, `--ai-default`).
- `crates/os-cli/src/registry.rs` `preview()` mit `cfg!(test)` (nur Unit-Tests von `os-cli`) und Test `…_defaults_to_on`; `crates/os-cli/src/plan.rs` (nur Testmodul).
- `crates/os-mcp/src/tools/mod.rs` (nur Testmodul).
- `apps/desktop/src/ipc/transport/mock.ts` (nur Kommentar).
Keine Manifest-, Lockfile- oder Abhängigkeitsänderung; tokio 1.53.3 und rust-ini 0.21.1 unverändert.

## 7. Läufe (Mac mini, `CARGO_TARGET_DIR=/Volumes/osbuild/openspider/target-shared`)

Gültigkeit (Hinweis des Orchestrators zu fremden Programmen im gemeinsamen Ziel): **run1 ungültig** (Rust-Teil). **run2 und run3 gültig.** In beiden Läufen hat dasselbe gesperrte Skript jedes gestartete Programm selbst gebaut, bevor es gestartet wurde:
- `openspider` und `openspider-mcp` über `cargo test -p os-cli` bzw. `-p os-mcp`;
- `os-app-bridge` (`--features e2e-bridge`) sowie `os-cli`, `os-testsite` und `os-parity` unmittelbar vor Playwright.

- **run1** – `/Volumes/osbuild/openspider/ai-ki-schalter-run1.log` (Sperre 10:18:41): Formatierung rot (nur Umbrüche). Die Rust-Ergebnisse sind ungültig: Zwischen Abgleich (09:08) und Sperre hatten andere Agenten im gemeinsamen Ziel gebaut, und ihre neueren Artefakte galten als aktuell (Fehler „`with_setting_ai_default` nicht gefunden“). Vitest (`src/features/ai`, `src/ipc`, `src/app`: 30 + 3 Dateien, 166 + 35 Tests grün, 2 übersprungen), `typecheck` und `check:static` grün. Playwright ohne Bridge.
- **run2** – `/Volumes/osbuild/openspider/ai-ki-schalter-run2.log` (Sperre 10:45:37, `touch` erst unter der Sperre): fmt grün; Schema neu erzeugt (`UPDATE_GOLDEN=1`); os-model, os-ai, os-cli (lib 74, K4-19 5, F02, run_task_inproc), os-mcp (lib 90, K4-19, F02, tools_process, server_process, ai_preview_tools) grün; os-app lib 126 grün, K4-19 6/6 grün, `acceptance_f02_ai_ipc` grün, `settings_store` 14/15 (siehe 5); clippy (5 Pakete, all-targets, `-D warnings`) und clippy der Bridge grün. Playwright WebKit + Chromium: 14/16 grün; K4-19 Test 2 rot (`err-unknown-setting`: `settings.set` nimmt keine neuen Anbieter-Schlüssel an). Daraufhin auf `OPENSPIDER_API_BASE_*` umgestellt.
- **run3** – `/Volumes/osbuild/openspider/ai-ki-schalter-run3.log`: K4-19-Spec und `e2e/alpha/export.spec.ts` (CLI = UI mit der Testumgebung der CLI), typecheck, check:static. Sperre 11:04:45, Bridge und Werkzeuge im selben Skript gebaut; alles grün, Playwright 16/16 (WebKit + Chromium, darunter beide K4-19-Tests und 6 Export-Paritätstests CLI = UI).

**Noch offen:** voller Durchgang (fmt, clippy workspace, `cargo test --workspace -- --skip zeitbudget::`, `scripts/ci/zeitbudget.sh --workspace`, App typecheck/test/test:zeitbudget/check:static, Bridge, Playwright vollständig WebKit + Chromium). Angekündigt, wartet auf Zuweisung eines warmen Baums bzw. die GitHub-CI.

## 8. Nacharbeit SCHALTER-N1 (Entscheidungen des Orchestrators vom 01.12.2026)

Basis: `git merge origin/main` (ec3e82b1, U03 „KI-Konten“ und Schlüssel-Fix) ohne Konflikte.

1. **`settings_store.rs::external_changes_are_picked_up_by_reload`:** Der Test setzt den Schalter jetzt ausdrücklich auf „aus“ (Testumgebung); die Erwartung an die gemeldeten Schlüssel ist unverändert. Freigegeben, nur dieser Test.
2. **Unlesbare `settings.toml` → Schalter aus.**
   - App, gebaut in `crates/os-app/src/settings_store.rs`: Fehlerhafte oder nicht lesbare Datei → Standardwerte mit Schalter aus (`choice_unknown`). Nach einem Neustart liegt die Datei nur noch als `settings.toml.broken` vor; solange keine neue `settings.toml` existiert, bleibt der Schalter aus (`missing`, auch bei `reload`). Speichert der Nutzer eine Einstellung, gilt deren Wert. Test: `os-app` `tests/ki_schalter_k4_19.rs::an_unreadable_settings_file_turns_the_switch_off_until_the_user_sets_it`.
   - CLI, MCP, KI-Warteschlange und Benachrichtigung: Bei unlesbarer Datei waren sie schon „aus“ (Fundstellen in Abschnitt 1). Test für die CLI: `os-cli` `tests/ki_schalter_k4_19.rs::an_unreadable_settings_file_turns_the_switch_off_in_the_cli`.
   - **Offene Lücke, nicht gebaut (fremder Produktcode):** Hat die App die kaputte Datei schon beiseitegelegt (nur `settings.toml.broken`, keine `settings.toml`), lesen CLI und MCP „keine Datei“ und damit den Standard „an“. Die App bleibt in diesem Zustand „aus“. Die zentrale Stelle für alle Nicht-App-Wege wäre `AppSettings::load` in `crates/os-model/src/settings.rs:321` (Zweig `NotFound`): „liegt `settings.toml.broken` daneben, Schalter aus“. Dieselbe Regel steht in der App in `settings_store.rs` `missing`. Sie wirkt auf `os-cli/src/registry.rs:161`, `exec.rs:413`, `mail.rs:8/67`, `os-mcp/src/cli.rs:121`, `os-ai/src/run/mod.rs:67` und `os-analyze/src/compare/change/notification.rs:128`. Bitte freigeben, wenn gewünscht.
3. **`PreviewSwitch::default()`** (`crates/os-ai/src/preview.rs`) folgt jetzt `AiAppSettings::SWITCH_DEFAULT` statt eines abgeleiteten „aus“. Der Test `os-ai` `acceptance_f01_preview::preview_switch_is_on_by_default` prüft das: alt `!PreviewSwitch::default().is_on()`, neu `is_on()` und gleich `from_settings(&AppSettings::default())`.
4. **Texte mit „Vorschau“:**

| Schlüssel | de alt → neu | en alt → neu |
|---|---|---|
| `ai-placeholder-note` | „Diese KI-Funktion ist Teil der Vorschau und folgt in einer späteren Version.“ → „Diese KI-Funktion folgt in einer späteren Version.“ | „This AI feature is part of the preview and will follow in a later version.“ → „This AI feature will follow in a later version.“ |
| `ai-settings-accounts-later` | „Schlüssel und Verbindungstest der KI-Anbieter folgen in einer späteren Version der Vorschau.“ → **entfernt** | „Keys and the connection test of the AI providers follow in a later version of the preview.“ → **entfernt** |

   - `ai-settings-accounts-later` wird seit U03 nirgends mehr verwendet und ist deshalb entfernt, nicht umformuliert.
   - Übrig bleibt nur „SERP-Vorschau“ / „SERP preview“ (`ai-suggestions-serp`, Darstellung eines Suchergebnisses). Das ist kein Produktstatus und bleibt.
   - Außerhalb `features/ai` gibt es keine KI-bezogenen „Vorschau“/„preview“-Texte; die übrigen Treffer meinen Bild-, Segment- und SERP-Vorschauen.
   - Kein Bestandstest prüfte den alten Wortlaut. Neu im Vitest `preview-k4-19.test.tsx`: Kein KI-Text (außer SERP-Vorschau) enthält „Vorschau“/„preview“.
5. **Fremde Dateien:** `os-app` `runtime/mod.rs`, `settings_store.rs`, die Bridge mit `--ai-default` und `os-cli` `registry.rs` `preview()` hat der Orchestrator am 01.12.2026 freigegeben. Ebenso freigegeben: `os-ai/src/preview.rs` (Punkt 3) und der Test `settings_store.rs` (Punkt 1).

### Visuelle Baselines der Szene `settings`

- **Was sich ändert:** Die Szene `settings` (`apps/desktop/src/harness/entry.tsx:160`, `SettingsFrame` ohne Anker = Seite Allgemein, Mock-Kern) zeigt den Schalter mit der neuen Beschriftung „KI“/„AI“. Betroffen sind die Bilder `settings-{de,en}-{light,dark}-{compact,normal}.png`.
- **Wo sie liegen:** Es gibt sie nur für Linux, unter `apps/desktop/e2e/visual/baselines/linux/{chromium-1,webkit-2}/screenshots.spec.ts/`, 16 Dateien. Das Schema lautet `baselines/{platform}/{projectName}/{testFilePath}/…` (`docs/plan/M2-acceptance/e2e/ausfuehrung.md:37`). Für `darwin` und `win32` sind keine Baselines eingecheckt; laut `e2e/visual/README.md` sind die Linux-Bilder nur Entwicklungsstand.
- **Neu erzeugen** (`ausfuehrung.md:10/33`):
  1. Unter Linux `npx playwright test -c apps/desktop/e2e/visual/playwright.config.ts --workers=4 --update-snapshots` ausführen.
  2. Danach zwingend ohne `--update-snapshots` gegenprüfen und die Bildänderung begründen.
  - Für macOS sieht `ausfuehrung.md:43–44` dasselbe vor (`--project=webkit-2 --workers=1`) als nativen Erstaufbau nach visueller Prüfung. Weil es noch keine darwin-Baselines gibt und der Erstaufbau eine gesonderte Abnahme ist, habe ich auf dem Mini keine erzeugt.
- **Was ohne Neuerzeugung rot wird:** `e2e/visual/screenshots.spec.ts` (`toHaveScreenshot` der Szene `settings`) in allen 8 Fällen je Linux-Projekt.
- **CI:** Kein Workflow unter `.github/workflows/` startet `e2e/visual/playwright.config.ts`; die visuelle Suite läuft nur von Hand bzw. im Abnahmeprotokoll. `e2e/visual/language.spec.ts` läuft im Hauptlauf und macht keine Screenshots, ist also nicht betroffen.

### Smoke- und Gate-Skripte mit frischem `OPENSPIDER_HOME` (nicht geändert)

| Fundstelle | Schritt | Einschätzung |
|---|---|---|
| `integrations/scripts/smoke.mjs:91–93` (Workflow `integrations.yml`, Live-Smoke) | `openspider mcp --allow read,crawl,write,cost` mit frischem Home, Vergleich `tools/list` = `registry()` | **Wird rot.** `registry()` (`validate.mjs:21`) zieht ohne `preview` die vier KI-Werkzeuge ab; der Server bietet sie bei Schalter an. Lösung: dort `registry(undefined, { preview: true })` oder im Home den Schalter setzen. |
| `integrations/scripts/smoke.mjs:64–66` | `tools/list` nur `read` | Unverändert, die KI-Werkzeuge haben die Klasse `cost`. |
| `scripts/gate/cli_e2e.sh:26–37` | Crawl mit `--save-report "Crawl Overview"`, Zeilenzahl gegen `tests/golden/out-basic-site/crawl_overview.csv` | **Wahrscheinlich rot.** Laut K4-89 enthält „Crawl Overview“ bei Schalter an die KI-Tabs; die Zeilenzahl ändert sich. Die übrigen Exporte (Internal:All, 4xx, All Inlinks, Redirect Chains) sind keine KI-Tabs. |
| `scripts/release/archive-compat-fixture.mjs:72–77` | `--export-tabs Internal:All` einer Archivdatei gegen Golden | Voraussichtlich unverändert (kein KI-Tab); KI-Spalten in Internal bei Schalter an nicht geprüft. |
| `scripts/smoke/installed.py` | Exporte prüfen nur Kopfzeile, Spaltenzahl und Sitemap | Unverändert. Die Crawls laufen mit KI-Schritt „AI Search“, der keinen Request sendet. |
| `scripts/q03/cli-run.py` | Laufzeitmessung `--crawl` | Kein Inhaltsvergleich; der zusätzliche Analyse-Schritt „AI Search“ kann die Messzeit leicht ändern. |
| `scripts/gate/mcp_e2e.sh` | ruft Rust-Tests auf (`server_process` u. a.) | Unverändert; diese Tests haben jetzt die Testumgebung „aus“. |
| `scripts/ci/linux-core.sh` Schritt `golden` | `os-cli` `tests/linux_server.rs` über `common::Env` | Unverändert (Testumgebung „aus“). |
| `.github/workflows/parity.yml` | Paritätslauf gegen `tests/golden/parity/*/ref` | Nicht geprüft, ob er mit frischem Home läuft; bei Reports mit Tab-Liste wäre die Wirkung wie bei `cli_e2e.sh`. |

### Rot ohne Freigabe (SCHALTER-N1)

- **`os-mcp` `tests/m2_process.rs::exports_match_core_cli_writers_and_obey_path_and_overwrite_protection` (rot, nicht angepasst).**
  - Ursache: Der Test speichert `AppSettings::default()` (Exportordner), also jetzt mit `preview_enabled = true`. Der Kommentar im Test sagt dagegen „Schalter aus (Datenordner ohne `ai_app`)“.
  - Folge: Der MCP-Report „Crawl Overview“ enthält die KI-Tabs, die Erwartung `without_ai` nicht (`m2_process.rs:285`). Meine Hilfe `seed_ai_off` greift nicht, weil die Datei schon existiert.
  - Vorschlag wie bei `settings_store.rs`: Im Test `app.ai_app.preview_enabled = false;` (Testumgebung). Bitte freigeben.
- Die neuen Testprogramme aus main (U03, Schlüssel-Fix, D06) sind mit der Testumgebung grün: `os-app` `acceptance_u03_*` (10), `ai_accounts*` (5), `fix_ai_key_echo_app`, `acceptance_d06_*` (2); `os-ai` `fix_ai_key_echo_*` (3). Vitest `acceptance-u03`, `accounts-u03` und `acceptance-d06` sind ebenfalls grün.

### run4 – `/Volumes/osbuild/openspider/ai-ki-schalter-run4.log` (gültig)

- Sperre 11:21:45, Basis Merge origin/main ec3e82b1.
- `touch` unter der Sperre. Jedes gestartete Programm (`openspider`, `openspider-mcp`, `os-app-bridge` für Clippy) hat `cargo test` bzw. `cargo clippy` desselben Paketes im selben Skript gebaut.
  - Der vorgeschaltete Sammel-Build `bins` brach an der Schreibweise ab (`--bins` darf in einem Aufruf nur einmal stehen).
  - Keiner der Tests startet ein Programm aus einem anderen Paket als dem getesteten.
- **Rust:**
  - fmt grün.
  - os-model, os-ai (lib, F01, provider_matrix, `fix_ai_key_echo_*`), os-cli (lib, K4-19 mit neuem Test unlesbare Datei, F02, `run_task_inproc`, `b4_startfix_mail`) grün.
  - os-mcp grün bis auf `m2_process` (s. o.); `ki_schalter_k4_19`, F02, `tools_process`, `server_process`, `acceptance_k11_mcp`, `acceptance_resume`, `ai_preview_tools` grün.
  - os-app grün: lib, K4-19 7/7, `acceptance_f02_ai_ipc`, `settings_store` 15/15, U03-, Konten-, Schlüssel-Fix- und D06-Programme.
  - clippy der fünf Pakete (`--all-targets -D warnings`) und der Bridge grün.
- **App:**
  - `npm ci` und `typecheck` grün.
  - Vitest `src/features/ai` + `src/features/settings`: 31 Dateien, 221 Tests grün, 2 übersprungen.
  - `check:static` grün (35 Tests).

## 9. Nacharbeit SCHALTER-N2 (Freigaben des Orchestrators vom 01.12.2026)

Basis: Merge `int/w6d-1201` (77c15c07: D02a, D02b, K4-73, Fix der Prüfansicht, PLUGIN-N1).
- Konflikt in `crates/os-mcp/src/tools/mod.rs` (Testmodul): Ich habe die Fassung aus `int` übernommen. Die Prüfung des Standards entfällt dort, denn mit PLUGIN-N1 hängt die Werkzeugliste nicht mehr vom Schalter ab; den Standard prüft `os-model`.

1. **`os-mcp` `m2_process.rs::exports_match_core_cli_writers_and_obey_path_and_overwrite_protection`:** Der Test setzt den Schalter jetzt ausdrücklich auf „aus“ (alt: `AppSettings::default()` mit stillschweigendem „aus“; neu: zusätzlich `ai_app.preview_enabled = false`). Grün.
2. **Beiseitegelegte Datei:** Gebaut in `crates/os-model/src/settings.rs`.
   - `AppSettings::load` gibt im Zweig `NotFound` jetzt `AppSettings::without_file(dir)` zurück: Standardwerte, aber Schalter aus, wenn `settings.toml.broken` daneben liegt (`AppSettings::broken_aside`).
   - Die App (`settings_store.rs` `missing`) nutzt dieselbe Funktion.
   - Damit gilt die Regel auf allen Wegen: App, CLI, MCP, KI-Warteschlange und Benachrichtigung.
   - Tests:
     - `os-model` `config::ai::tests::a_settings_file_set_aside_as_broken_turns_the_switch_off_until_a_readable_file_names_it`
     - `os-cli` `ki_schalter_k4_19::a_settings_file_set_aside_as_broken_keeps_the_switch_off_in_the_cli`
   - Spec-Nachtrag geschrieben: `docs/spec/05-ui.md` UI-004, unter K4-19.
3. **`scripts/gate/cli_e2e.sh`:** Das Skript legt vor dem Lauf `settings.toml` mit `[ai_app] preview_enabled = false` im frischen `OPENSPIDER_HOME` an; das ist der Weg, über den die CLI den Schalter liest. Golden unverändert. Ergebnis in run5: alle fünf Exporte stimmen mit dem Golden überein, auch `crawl_overview.csv` mit 493 Zeilen.
4. **Integrationen:** Mit PLUGIN-N1 fehlen die vier KI-Platzhalter in `tools/list` in beiden Schalterstellungen, und `registry()` (`validate.mjs`) berücksichtigt `available`. `node scripts/validate.mjs` und `npm test` in `integrations` (11/11) sind am gemergten Stand grün. `smoke.mjs` braucht ein installiertes Programm und Claude Code und lief nicht. Statisch ist der frühere Befund zu `smoke.mjs:91–93` erledigt: Erwartung und Angebot enthalten die Platzhalter beide nicht. Nichts geändert.
5. **Neue Pakete gegen den Standard „an“:** Grün sind:
   - os-ai: `acceptance_d02b_core`
   - os-analyze: `acceptance_d02a_tab`
   - os-export: `acceptance_d02a_export`
   - os-app: `acceptance_d02a_app`, `acceptance_d02b_app`, `acceptance_d02b_suggest`, `ai_cost_budget`, `ai_decisions_run_price`, `fix_k4_73_app`
   - Vitest: `features/ai/decisions/**` (im Lauf `src/features/ai` enthalten)
   - Playwright: `ai-decisions/decisions.spec.ts`, `ai-decisions-run/d02b.spec.ts`, `acceptance/d02b-run.spec.ts`

   Keiner dieser Tests musste umgestellt werden.
   - **Befund, nicht umgebogen:** `os-ai` `tests/fix_k4_73.rs::required_structured_data_types_stays_input_unavailable` ist rot (`fix_k4_73.rs:210`, Statuszählung `Skipped (input unavailable)` ist `None` statt 22).
     - Der Test liest keine Einstellungen: `RunEnv` aus `run_support.rs:84` mit `switch: PreviewSwitch::ON`. Er hängt also nicht am Standard des Schalters, und meine Änderungen berühren den Pfad nicht.
     - Ob er auf `int/w6d-1201` selbst rot ist, habe ich nicht geprüft. Die übrigen fünf Tests der Datei und `fix_k4_73_app` sind grün.
6. **Visuelle Baselines der Szene `settings`:** Nicht angefasst, weiterhin offen (siehe Abschnitt 8).

**Umgestellte Tests in N2:**

| Test | alt | neu |
|---|---|---|
| `os-mcp` `m2_process.rs::exports_match_core_cli_writers_and_obey_path_and_overwrite_protection` | Standard-Einstellungen gespeichert (stillschweigend „aus“) | Schalter ausdrücklich „aus“ (Testumgebung, freigegeben) |
| `os-mcp` `acceptance_f02_ai_switch.rs::switch_on_by_default_lists_the_four_ai_tools_with_cost_allowed` (meine K4-19-Fassung; in `int` hieß er `switch_off_by_default_hides_…`) → `the_default_lists_none_of_the_four_placeholder_tools_even_with_cost_allowed` | Standard: alle vier KI-Werkzeuge in `tools/list` | Standard: keines der vier (PLUGIN-N1, Platzhalter in keiner Stellung) |
| `os-mcp` `ki_schalter_k4_19.rs::openspider_mcp_follows_the_switch_default_and_a_stored_off` | KI-Werkzeuge folgen dem Schalter | KI-Werkzeuge in keiner Stellung; der Standard wird über `list_catalog` (KI-Tabs) geprüft |

### run5 – `/Volumes/osbuild/openspider/ai-ki-schalter-run5.log` (gültig)

Sperre 11:40:07 bis 12:00:35. `touch` aller eigenen und gemergten `*.rs` unter der Sperre. Jedes gestartete Programm wurde im selben Lauf gebaut: `openspider`/`openspider-mcp` über `cargo test`, Release-`openspider`/`os-testsite` im Gate-Skript, `os-app-bridge`, `os-cli`, `os-testsite` und `os-parity` vor Playwright.

| Schritt | Exit |
|---|---|
| fmt (schreiben / prüfen) | 0 / 0 |
| os-model (lib, F01, settings_update, settings_split) | 0 |
| os-ai (lib, F01, provider_matrix, d02b_core, fix_k4_73) | **101** (nur `fix_k4_73::required_structured_data_types_stays_input_unavailable`, Befund oben) |
| os-analyze (`acceptance_d02a_tab`) | 0 |
| os-export (`acceptance_d02a_export`) | 0 |
| os-cli (lib, K4-19, F02) | 0 |
| os-mcp (lib, K4-19, F02, m2_process, tools_process, server_process, ai_preview_tools, agent042) | 0 |
| os-app (lib, K4-19, F02-IPC, settings_store, d02a, d02b ×2, ai_cost_budget, ai_decisions_run_price, fix_k4_73_app) | 0 |
| clippy (7 Pakete, all-targets) / clippy Bridge | 0 / 0 |
| `scripts/gate/cli_e2e.sh` | 0 |
| integrations: `npm ci` / `validate.mjs` / `npm test` | 0 / 0 / 0 |
| App: `npm ci` / typecheck / Vitest `features/ai` + `features/settings` (37 Dateien) / `check:static` | 0 / 0 / 0 / 0 |
| Bridge / Werkzeuge bauen | 0 / 0 |
| Playwright `--list` / Lauf (K4-19, F02, ai/preview, d02a, d02b ×2; WebKit + Chromium, ein Worker) | 0 / 0 (26/26) |

**Offen:** Befund `fix_k4_73.rs:210`; visuelle Baselines der Szene `settings`; `smoke.mjs` nur statisch geprüft; voller Durchgang in der CI.

## 10. Nacharbeit SCHALTER-N3 (Befund B1 der unabhängigen Abnahme)

Basis: Merge `int/w6e-1201` (2fd56b7c, mit N2, U02 und Layoutfix), dann `ai/ki-schalter-tests` (67da73af, Abnahmetests und Bericht `ki-schalter-tests.md`); beide ohne Konflikt.

**B1 bestätigt und behoben.**
- Ursache wie vom Tester genannt: `offered(preview)` in `crates/os-mcp/src/tools/mod.rs` ersetzte `list_catalog` beim Start mit ausgeschaltetem Schalter fest durch `ListCatalogWithoutAi`. `list.rs` prüfte danach `ai && (ctx.ai_preview)()` und konnte den Startzustand deshalb nur einschränken, nie erweitern.
- Betroffen waren beide ausgelieferten Server: `openspider mcp` / `openspider-mcp` (`os-mcp/src/cli.rs`, Schalter einmal beim Start gelesen) und der In-App-Server (`os-app/src/mcp/mod.rs`, `offered(Schalter beim Bau)`).
- Lösung: neue Funktion `tools::offered_live()` mit allen verfügbaren Werkzeugen, ohne Festlegung beim Start. Beide Server nutzen sie. Über KI-Daten entscheidet jedes Werkzeug bei jedem Aufruf aus `ToolContext::ai_preview`, der Schalterquelle der Server.
- `offered(preview)` bleibt für Tests und Einbettungen ohne Schalterquelle unverändert. Die Werkzeugliste hängt weiterhin nicht am Schalter (17 Werkzeuge, K4-104).

**Werkzeuge mit KI-Daten – Befund je Werkzeug:**

| Werkzeug | fror den Startzustand ein? | Grundlage |
|---|---|---|
| `list_catalog` | **ja** (behoben) | `offered` → `ListCatalogWithoutAi` |
| `crawl_overview` | nein | `tabs::configured_for_switch(…, (ctx.ai_preview)())` je Aufruf (`crawl_overview.rs:61`) |
| `list_issues` | nein | dito (`list_issues.rs:95`) |
| `query_urls` | nein | dito (`query_urls.rs:95`) |
| `url_details` | nein | dito (`url_details.rs:153/160`) |
| `export` | nein | `hide_ai = !(ctx.ai_preview)()` je Aufruf (`export.rs:238`) |
| `compare_crawls` | nein | `hide_ai_tabs(!(ctx.ai_preview)())` je Aufruf (`compare_crawls.rs:104`) |
| `sql_query` | nein | liest den Schalter gar nicht und gibt rohes SQL über die Crawl-Datei aus; K4-89 nennt das Werkzeug nicht (Hinweis, kein Befund) |
| In-App-Server (alle obigen) | **ja**, nur `list_catalog` (behoben) | `offered(preview)` beim Bau des Servers |

Tests „Server läuft, Schalter aus → an → aus“ (`// spec: UI-004 [M4]`) für das eine Werkzeug, das einfror, auf beiden Servern:
- `os-mcp` `tests/ki_schalter_k4_19.rs::a_running_server_follows_the_switch_aus_an_aus_in_list_catalog`: Server mit `offered_live` und umschaltbarer Quelle; die Werkzeugliste bleibt gleich.
- `os-app` `tests/ki_schalter_k4_19.rs::the_in_app_mcp_server_follows_the_switch_aus_an_aus_without_restart`: ein Server, Umschalten über `settings.set`.
- Abnahmetest `os-cli` `acceptance_k4_19_mcp::a_running_server_follows_a_change_of_the_switch_in_both_directions`: jetzt grün.

**Spec-Sätze (a)/(b)** in 05 UI-004 unter SCHALTER-N1/N2 ergänzt (Entscheidung des Orchestrators 01.12.2026, aus U1/U2).
- (a) Test: `os-app` `ki_schalter_k4_19::saving_another_setting_after_an_unreadable_file_writes_the_switch_as_off`. Geprüft werden die unlesbare Datei und die beiseitegelegte Datei: Die neue Datei enthält `preview_enabled = false`, und nach einem Neustart bleibt der Schalter aus. Der Abnahmetest `after_saving_another_setting_the_readable_file_decides` legt den Wert nicht fest, deshalb dieser eigene Test.
- (b) ist schon abgedeckt durch `os-model` `config::ai::tests::a_settings_file_set_aside_as_broken_turns_the_switch_off_until_a_readable_file_names_it` (lesbare Datei ohne Schlüssel neben `.broken` → an).

**Text aus U02:** `ai-log-err-preview-off` de „Die KI-Vorschau ist ausgeschaltet.“ → „KI ist ausgeschaltet.“, en „The AI preview is switched off.“ → „AI is switched off.“ Gefunden hat ihn der Vitest-Wächter `preview-k4-19.test.tsx` am gemergten Stand (run6 rot, run7 grün). Kein Test prüfte den alten Wortlaut.

**Abnahmetests:** alle unverändert übernommen und grün.
- Rust: `acceptance_k4_19_settings` 7/7, `_from_env` 1/1, `_no_request` 3/3, `_cli` 3/3, `_mcp` 4/4.
- Vitest: `acceptance-k4-19.test.tsx` grün.

Ich halte keinen der Abnahmetests für falsch.

### run6 / run7 (gültig; Sperre, `touch` aller eigenen und gemergten `*.rs`, `openspider` und `openspider-mcp` über `cargo test` im selben Lauf gebaut)

| Lauf / Schritt | Exit |
|---|---|
| run6 fmt (schreiben / prüfen) | 0 / 0 |
| run6 os-model lib | 0 |
| run6 os-mcp vollständig (alle Ziele, `--skip zeitbudget::`) | 0 |
| run6 os-cli (lib, ki_schalter_k4_19, acceptance_k4_19_cli, acceptance_k4_19_mcp, acceptance_f02_ai_switch) | 0 |
| run6 os-app (lib, ki_schalter_k4_19, acceptance_k4_19_settings/_from_env/_no_request, settings_store, acceptance_f02_ai_ipc, acceptance_v01_app, beta_n04) | 0 |
| run6 clippy os-model/os-mcp/os-cli/os-app (all-targets) | 0 |
| run6 npm ci / typecheck | 0 / 0 |
| run6 Vitest (acceptance-k4-19, preview-k4-19, preview) | **1** (Text aus U02, behoben) |
| run6 check:static | 0 |
| run7 Vitest `src/features/ai` (33 Dateien) / check:static | 0 / 0 |

Logs: `/Volumes/osbuild/openspider/ai-ki-schalter-run6.log`, `…-run7.log`.

**Offen:** visuelle Baselines der Szene `settings`; Befund `fix_k4_73.rs:210` aus N2 (hier nicht erneut gelaufen); voller Durchgang in der CI.

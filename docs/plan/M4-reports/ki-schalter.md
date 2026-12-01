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

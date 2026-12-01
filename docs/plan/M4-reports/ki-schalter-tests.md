# Unabhängige Abnahme: Schalter „KI“ ab Release 1.1 (Klärung K4-19)

Testagent, unabhängig vom Bau (Bericht `ki-schalter.md` und die Tests des Bauers mit „ki_schalter“/„k4_19“/„K4-19“ im
Namen oder Inhalt nicht gelesen; Fixtures unter `tests/fixtures/ai/k4-19/` nicht verwendet). Zweig `ai/ki-schalter-tests`
ab `int/w6e-1201` (2fd56b7c). Grundlage allein die Spec: 05 UI-004 (Nachtrag 01.12.2026 K4-19, Nachtrag SCHALTER-N1/N2,
Nachträge 29.11.2026 inkl. K4-89), 08 AI-018 und AI-009, 10 AGENT-030 und AGENT-042 (Nachträge 01.12.2026, K4-104).

Hinweis zur Unabhängigkeit: Beim Lesen des Produktcodes nach Schnittstellen standen in drei Produktdateien Unit-Tests des
Bauers mit K4-19-Bezug im selben Modul (`crates/os-app/src/settings_store.rs`, `crates/os-app/src/commands/ai_preview.rs`,
`crates/os-cli/src/registry.rs`, je `#[cfg(test)]` am Dateiende); sie wurden dabei gesehen, nicht übernommen.

## Urteil

**Abgenommen mit Befunden.** Alle Kriterien von K4-19 und SCHALTER-N1/N2 sind auf allen geprüften Wegen (Modell, App-Schicht,
CLI, MCP, Oberfläche) erfüllt; kein KI-Request ohne Schlüssel und Einwilligung. Ein Befund (B1, mittel) am MCP-Server:
Wird `openspider mcp` mit ausgeschaltetem Schalter gestartet und der Schalter danach eingeschaltet, liefert `list_catalog`
bis zum Neustart des Servers keine KI-Tabs. Das betrifft K4-89 („Maßgeblich ist der Schalter … zum Zeitpunkt der
Ausgabe“), nicht den neuen Standard; der Test bleibt rot stehen.

## Kriterium → Test → Ergebnis

Ergebnisse aus Lauf 1, bestätigt in Lauf 3 (nach Entfernen eines unbenutzten Imports); Gegenproben aus Lauf 2.

| Kriterium (Spec) | Test | Ergebnis |
|---|---|---|
| UI-004 K4-19: neue Installation (leerer Ordner) → an, vier KI-Tabs, KI-Einstellungen mit Standardwerten | `os-app/tests/acceptance_k4_19_settings.rs::a_new_installation_has_the_switch_on_and_shows_the_four_ai_tabs` | grün |
| dasselbe über den ausgelieferten Konstruktor `AppConfig::from_env` (OPENSPIDER_HOME, Speicher-Schlüsselablage) inkl. 1.0.x und „aus“ | `os-app/tests/acceptance_k4_19_from_env.rs::the_shipped_app_configuration_follows_the_default_and_the_stored_value` | grün |
| 1.0.x-Datei ohne Schlüssel → an; übrige Einstellungen bleiben (Laden, Speichern einer anderen Einstellung, Neustart) | `…_settings.rs::a_settings_file_from_1_0_x_without_the_key_turns_the_switch_on_and_keeps_other_values` (Fixture `settings-1.0.4.toml`, Format von v1.0.4) | grün |
| gespeichertes „aus“ → aus, keine KI-Tabs; bleibt nach Laden/Speichern/Neustart; interner Name `[ai_app] preview_enabled` | `…_settings.rs::a_stored_off_stays_off_across_load_save_and_restart` | grün |
| SCHALTER-N1: unlesbare `settings.toml` (kein TOML) → aus, übrige Werte Standard, auch nach Neustart | `…_settings.rs::an_unreadable_settings_file_turns_the_switch_off` | grün |
| SCHALTER-N1: `settings.toml` ohne Leserecht (Unix) → aus | `…_settings.rs::a_settings_file_without_read_permission_turns_the_switch_off` | grün |
| SCHALTER-N2: nur `settings.toml.broken` → aus (Modell und App, auch nach Neustart); danach gespeicherter Wert gilt | `…_settings.rs::only_a_broken_file_aside_keeps_the_switch_off_until_a_value_is_saved` | grün |
| SCHALTER-N1/N2: nach Speichern einer anderen Einstellung bzw. mit wieder lesbarer Datei gilt deren Wert (App = Modell) | `…_settings.rs::after_saving_another_setting_the_readable_file_decides` | grün (Wert siehe U1) |
| K4-19 + AI-018/AI-009: Standard (an), kein Schlüssel, keine Einwilligung, Bibliotheksfrage `page-type` aktiv, automatische Ausführung → 0 Requests an alle vier Anbieter (alle Basis-URLs auf dem ai-mock), 0 Zeilen KI-Protokoll | `os-app/tests/acceptance_k4_19_no_request.rs::with_defaults_no_key_and_no_consent_a_crawl_sends_no_ai_request` | grün |
| dasselbe mit Schlüsseln (Anthropic, OpenAI, OpenRouter), ohne Einwilligung → 0 Requests | `…_no_request.rs::with_keys_but_without_consent_a_crawl_sends_no_ai_request` | grün |
| Gegenprobe des Wächters: mit Schlüsseln und Einwilligung erreicht derselbe Aufbau den Mock | `…_no_request.rs::control_with_keys_and_consent_the_same_crawl_reaches_the_mock` | grün (Wächter sieht Requests) |
| CLI folgt Einstellung und Standard: Katalog `--list-exports --json` (leer/1.0.x → KI-Namen, „aus“ → keine); die CLI schreibt die 1.0.x-Datei nicht um | `os-cli/tests/acceptance_k4_19_cli.rs::the_cli_catalog_follows_the_default_and_a_stored_off` | grün |
| CLI SCHALTER-N1/N2: unlesbare Datei → aus (CLI läuft, Exit 0); nur `.broken` → aus; lesbare Datei „an“ daneben → an | `…_cli.rs::the_cli_turns_the_switch_off_for_an_unreadable_or_broken_settings_file` | grün |
| CLI Export: „Crawl Overview“ derselben Crawl-Datei (über die CLI gecrawlt) – Standard und 1.0.x mit KI-Tabs, „aus“ und unlesbare Datei ohne | `…_cli.rs::the_crawl_overview_export_follows_the_switch` | grün |
| AGENT-042/AGENT-030 (K4-104): `tools/list` von `openspider mcp` in beiden Stellungen dieselben 17 Werkzeuge, keiner der vier KI-Platzhalter; Aufruf eines Platzhalters = Antwort wie unbekanntes Werkzeug | `os-cli/tests/acceptance_k4_19_mcp.rs::tools_list_offers_the_same_17_tools_without_ai_placeholders_in_both_positions` | grün |
| MCP KI-Daten: `list_catalog kind=tabs` – leer/1.0.x → vier KI-Tabs; „aus“, unlesbare Datei, nur `.broken` → keine | `…_mcp.rs::catalog_tabs_follow_the_default_and_the_stored_value` | grün |
| MCP KI-Spalten: `list_catalog kind=columns tab=Internal` einer Crawl-Datei mit aktiver Frage `page-type` – Standard mit `AI Page Type …`, „aus“ ohne | `…_mcp.rs::ai_columns_in_the_catalog_follow_the_switch` | grün |
| K4-89 „zum Zeitpunkt der Ausgabe“ am laufenden MCP-Server, beide Richtungen | `…_mcp.rs::a_running_server_follows_a_change_of_the_switch_in_both_directions` | **rot** (B1): an → aus wirkt, aus → an nicht |
| Beschriftung de „KI“, en „AI“ (Texte und Schalter im Einstellungsfenster, Standard eingeschaltet) | `apps/desktop/src/features/ai/acceptance-k4-19.test.tsx` „lautet in de „KI“ und in en „AI“ …“ | grün |
| „(Vorschau)“/„(Preview)“ in keinem Oberflächentext (alle `src/**/i18n/*.ftl`, gerenderter Text) | dieselbe Datei, „„(Vorschau)“ und „(Preview)“ kommen in keinem Oberflächentext vor …“ | grün |
| Standard → Abschnitt „KI“ der Einstellungen, KI-Konfigurationsseite, Menüeintrag; „aus“ → keiner | dieselbe Datei, zwei Tests „Standard: …“ / „gespeichertes „aus“: …“ | grün |
| Standard → vier KI-Tabs in der Tab-Leiste, „aus“ → keiner (Katalog vom Mock-Kern wie der Kern) | dieselbe Datei, „Tab-Leiste: …“ | grün |
| Umschalten speichert unter dem bisherigen internen Namen (`aiApp.previewEnabled`) | dieselbe Datei, „Umschalten im Einstellungsfenster …“ | grün |

Gegenproben (Lauf 2, lokaler Patch auf dem Mini, danach zurückgesetzt, nicht committet):

- **A – Standard auf „aus“** (`AiAppSettings::SWITCH_DEFAULT = false`): rot wie erwartet: `acceptance_k4_19_from_env` (`left: (false, 0)`, `right: (true, 4)` „neue Installation → an“), CLI `the_cli_catalog_follows_the_default_and_a_stored_off` und `the_crawl_overview_export_follows_the_switch`. Exit os-app 101, os-cli 101 (cargo bricht nach dem ersten roten Testziel ab; die übrigen Ziele liefen in A nicht).
- **B – unlesbare/beiseitegelegte Datei lässt den Schalter an** (`AppSettings::without_file`, `settings_store::choice_unknown`,
  CLI/MCP `unwrap_or(ON)`): rot wie erwartet: `acceptance_k4_19_settings` 4 von 7 rot (unlesbar, ohne Leserecht, nur `.broken`, Speichern nach unlesbarer Datei), CLI `the_cli_turns_the_switch_off_for_an_unreadable_or_broken_settings_file` (unlesbare Datei lieferte alle KI-Exporte) und `the_crawl_overview_export_follows_the_switch` (`AI Decisions`, `AI Suggestions`, `AI Search` statt keiner). Exit os-app 101, os-cli 101 (MCP-Ziel in B nicht mehr gelaufen).

Nach den Gegenproben wurde der Baum per `rsync` aus dem Worktree wiederhergestellt (Kontrolle: `SWITCH_DEFAULT: bool = true`, `unwrap_or(…::OFF)` in CLI und MCP), Lauf 3 auf diesem Stand.

## Befunde

### B1 (mittel) – `openspider mcp`: `list_catalog` folgt dem Einschalten erst nach einem Neustart des Servers

- Roter Test: `crates/os-cli/tests/acceptance_k4_19_mcp.rs::a_running_server_follows_a_change_of_the_switch_in_both_directions`
  (Lauf 1: `assertion left == right failed: aus → an ohne Neustart; left: {}; right: {"AI", "AI Decisions", "AI Search",
  "AI Suggestions"}`). Die Gegenrichtung (an → aus ohne Neustart) ist im selben Test grün.
- Fundstelle: `crates/os-mcp/src/tools/mod.rs`, `offered(preview)`: beim Start mit ausgeschaltetem Schalter wird
  `list_catalog` durch `ListCatalogWithoutAi` ersetzt; `crates/os-mcp/src/tools/list_catalog.rs`, `list()`: `let ai = ai &&
  (ctx.ai_preview)().is_on();` – das Ergebnis des Starts wird nur noch weiter eingeschränkt, nie erweitert.
  `crates/os-mcp/src/cli.rs` `execute` liest den Schalter für `offered` einmal beim Start.
- Spec: 05 UI-004, Nachtrag 29.11.2026 (K4-89): „Maßgeblich ist der Schalter in den App-Einstellungen zum Zeitpunkt der
  Ausgabe.“ (MCP-Werkzeuge ausdrücklich genannt); K4-19: CLI und MCP folgen derselben Einstellung.
- Wirkung: Nutzer, die den Schalter einmal ausgeschaltet hatten (oder deren Datei unlesbar war) und ihn in der App wieder
  einschalten, sehen im Agenten die KI-Tabs erst nach Neustart des MCP-Servers. Andere MCP-Werkzeuge (Tab-Listen über
  `ToolContext::ai_preview`) wurden in dieser Richtung nicht geprüft.

## Unklarheiten der Spec

- **U1 – Wert nach „Speichern einer Einstellung“ (SCHALTER-N1/N2):** „nach dem Speichern einer Einstellung … gilt deren
  Wert“ legt nicht fest, welchen Wert die neu geschriebene Datei für den Schalter nennt, wenn der Nutzer nach einer
  unlesbaren Datei eine *andere* Einstellung speichert. Das Produkt schreibt den Stand im Speicher, also
  `preview_enabled = false` (der Schalter bleibt aus, bis der Nutzer ihn einschaltet). Getestet ist nur, dass App und
  Modell/CLI dem Wert der Datei folgen; den Wert selbst habe ich nicht festgelegt.
- **U2 – lesbare Datei ohne Schlüssel neben `settings.toml.broken`:** „bis eine lesbare Datei den Wert nennt“ und „Datei
  ohne den Schlüssel → an“ (1.0.x-Regel) widersprechen sich für eine lesbare `settings.toml` ohne `[ai_app]` neben einer
  `.broken` (z. B. von Hand angelegt). Das Produkt behandelt sie wie 1.0.x (an). Nicht getestet.
- **U3 – „aus → an ohne Neustart“ am MCP-Server:** Der Wechsel ohne Neustart ist in UI-004 (29.11.) für die App
  festgelegt; für den MCP-Server folgt er nur aus K4-89 („zum Zeitpunkt der Ausgabe“). Falls der Orchestrator für den
  Werkzeugkatalog einen Neustart als zulässig ansieht, wäre B1 kein Befund, sondern eine Spec-Präzisierung.
- **U4 – „Standard-Einstellungen“ in der Oberfläche:** Den Standard liefert nur der Kern (`settings.get`). Der Vitest prüft
  die Oberfläche mit dem KI-Abschnitt, den der Rust-Test gegen den echten Kern als Standard bestätigt (gemeinsame Fixture
  `tests/fixtures/ai/k4-19-acceptance/ai-app-default.json`).

## Hinweise (kein Befund)

- Veraltete Kommentare: `crates/os-app/src/dto/app.rs` (`AiAppSettingsDto.preview_enabled`: „Standard aus“) und daraus
  erzeugt `apps/desktop/src/ipc/gen/AiAppSettingsDto.ts`; `crates/os-mcp/src/cli.rs` `preview_in` („fehlende … Datei:
  aus“ – tatsächlich Standard an). Nicht sichtbar für Nutzer.
- `AppConfig::new` (Testkonstruktor) setzt den Schalter ohne gespeicherten Wert auf „aus“ (`ai_switch_if_unset`), der
  ausgelieferte Weg `AppConfig::from_env` nicht; meine App-Tests laufen deshalb mit `with_setting_ai_default()` bzw. über
  `from_env`. Der Mock-Kern der Oberfläche (`DEFAULT_MOCK_SETTINGS`) hat keinen KI-Abschnitt (Schalter dort aus).
- Nach Code-Lektüre (nicht getestet) schreibt der ausgelieferte Start (`from_env`, `commands::update::on_startup` →
  `persist_startup_channel`) beim ersten Start den Update-Kanal in die Einstellungen; falls dabei die ganze Datei
  geschrieben wird, steht danach `preview_enabled = true` darin. Für den Schalter folgenlos. Im from_env-Test ist die
  Update-Prüfung abgeschaltet (kein Netz im Test).

## Nicht geprüft

- Tauri-Shell und echte Fenster (kein Playwright, Auftrag); Oberfläche nur mit Mock-Kern.
- `openspider-mcp` (Teststarter) – geprüft ist der ausgelieferte Weg `openspider mcp`.
- MCP-Werkzeuge `crawl_overview`, `list_issues`, `query_urls`, `url_details` mit KI-Daten (nur `list_catalog` Tabs/Spalten).
- KI-Warteschlange in CLI/MCP-Crawls und die Benachrichtigung (SCHALTER-N1 nennt sie) bei unlesbarer Datei.
- Netz-Wächter auf Socket-Ebene: geprüft über den ai-mock (alle vier Basis-URLs) und das KI-Protokoll der Crawl-Datei;
  ein Request an einen Host außerhalb der konfigurierten Basis-URLs wäre nur über das Protokoll sichtbar.
- Windows/Linux (nur macOS auf dem Mini); Ausgabe von `eprintln` im Leserecht-Test (bei bestandenem Test verschluckt; der
  Mini läuft als normaler Benutzer, Modus 000 ist dort nicht lesbar).

## Läufe

Mac mini, Baum `/Volumes/osbuild/openspider/wt/ai-s02`, unter `heavy.lock`; Zeiten aus `date` in den Logs.

| Lauf | Log | Beginn – Ende | Schritt → Exit |
|---|---|---|---|
| 1 | `/Volumes/osbuild/openspider/ki-schalter-tests-run1.log` | Di 01.12.2026 12:26:43 – 12:28:53 CET | build openspider 0; test os-app (3 Ziele, 11 Tests) 0; test os-cli (2 Ziele, 7 Tests, 1 rot B1) 101; fmt 0; npm ci 0; typecheck 0; vitest acceptance-k4-19 (6 Tests) 0; check:static 0 |
| 2 | `/Volumes/osbuild/openspider/ki-schalter-tests-run2.log` | Di 01.12.2026 12:29:38 – 12:33:20 CET | clippy 101 (unbenutzter Import `SecretStoreMut` in `acceptance_k4_19_no_request.rs`, danach behoben); Gegenprobe A: build 0, os-app 101, os-cli 101; Gegenprobe B: build 0, os-app 101, os-cli 101 (rot erwartet) |
| 3 | `/Volumes/osbuild/openspider/ki-schalter-tests-run3.log` | Di 01.12.2026 12:34:07 – 12:36:42 CET | fmt 0; clippy `-p os-app -p os-cli --all-targets -D warnings` 0; build openspider 0; test os-app (11 Tests) 0; test os-cli (7 Tests, 1 rot B1) 101 |

Vitest (Lauf 1) nach Änderungen nicht erneut gelaufen; die Testdatei der Oberfläche ist seit Lauf 1 unverändert.

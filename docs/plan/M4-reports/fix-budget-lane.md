# fix-budget-lane – Zeitbudgets in einer eigenen Spur ohne parallele Last (Phase 1: Bestandsaufnahme und Entwurf)

Stand: 30.11.2026, Basis `main` `eeac3e03`, Zweig `fix/budget-lane`. In Phase 1 wurde nur gelesen (git, Dateien, `gh` lesend,
`gate.sh` auf dem Mini per `cat`). Kein Test, kein Workflow und kein Skript ist geändert.

**Entscheidung des Nutzers (30.11.2026):** Tests mit hartem Zeitlimit laufen künftig in einem eigenen Lauf ohne parallele Last. Die
Grenzen bleiben unverändert; es entfällt nur die Last. Nichts in diesem Entwurf hebt eine Grenze an oder entfernt einen Test. Wo eine
Grenze fraglich wirkt, steht das unter den offenen Entscheidungen (Abschnitt 8).

## 0 Kurzfassung

| Technik | Zeitbudgets in der normalen Suite (laufen heute unter Last) | davon Grenze wörtlich aus der Spec | davon Testannahme | bereits in einer Spur, nächtlich oder `#[ignore]` |
|---|---|---|---|---|
| Playwright | 15 Fundstellen in 17 Tests (10 Budgets, 5 Kurzfristen; Tabelle 2.1) | 6 (dazu 1 teils) | 8 | 5 (UI-146 `-perf`, 2 Lag-Tests `-lag`, Nightly UI-148, Grid-Gate) |
| Vitest | 3 | 2 | 1 | 0 |
| Rust | 74 Testfunktionen | 29 (dazu 3 teils) | 42 | 28 `#[ignore = "Benchmark …"]` |

Vorschlag für Phase 2: zwei Pakete. **A (UI)** markiert die Playwright-Budgets mit dem Tag `@zeitbudget`, führt sie im Projekt
`<engine>-perf` mit einem Worker aus und macht aus den vier `*-lag`-Jobs in `ui-e2e.yml` vier Budget-Jobs. Die drei Vitest-Budgets
kommen in ein eigenes Vitest-Ziel. **B (Rust)** fasst die 74 Budget-Tests je Datei in einem Modul `zeitbudget` zusammen; die
Testnamen bleiben gleich. Der Hauptlauf überspringt sie mit `--skip zeitbudget::`, ein eigener Schritt führt sie mit
`--test-threads=1` aus, und zwar im selben Job und vor dem Löschen der Testprogramme. Wächter: für Playwright und Vitest ein
statischer Test, verlässlich. Für Rust nur eine Heuristik mit Ausnahmeliste; ob sie blockieren soll, ist eine offene Entscheidung.

Gelöst wären damit die Wackler `n04-live:17`, `control:6` und `lifecycle_hook.rs:114`. `overview:8` ist kein Budget, sondern ein
Wartepunkt mit der Standardfrist von 5 s; er wäre nur gelöst, wenn der Nutzer E-4 zustimmt. Nicht gelöst sind `polish/layout:12`
(Wartepunkt bzw. Testlimit) und `b4-enter` (Wartepunkt von 5 s; dafür gibt es das Diagnosepaket `fix/win-start-diag`).

## 1 Begriffe

- **Zeitbudget:** Der Test sagt „dauert höchstens n“. Er misst die Dauer einer Operation oder Reaktion und vergleicht sie mit einer
  festen Grenze. Er wird rot, wenn eine korrekte Operation nur langsamer ist.
- **Kurzfrist (Playwright):** Eine Erwartung mit einer explizit kurzen Frist (≤ 3 s), z. B. `toContainText(…, { timeout: 1000 })`.
  Faktisch verlangt sie eine Reaktionszeit und wird hier wie ein Zeitbudget behandelt.
- **Wartepunkt mit Obergrenze:** Der Test wartet bis zu n auf ein Ereignis und bricht sonst ab (Hängeschutz). Das ist kein Budget
  und bleibt, wo es ist.
- **Mindestdauer, Rate, Reihenfolge:** Kein Budget. Dazu zählen auch alle Prüfungen in simulierter Zeit (`start_paused`,
  `ManualClock`, Fake-Timer).

## 2 Bestandsaufnahme

### 2.1 Playwright (`apps/desktop/e2e/**`)

Projekte und Jobs heute (Belege in Abschnitt 3): Das Hauptprojekt `<engine>` läuft in `ui-e2e.yml` geteilt auf macOS-WebKit 1/3–3/3,
Windows-Chromium 1/2–2/2, Linux-Chromium 1/2–2/2 und Linux-WebKit 1/2–2/2. In `spec-coverage-m2.yml` läuft dieselbe Matrix noch einmal.
Die Worker-Zahl ist nirgends gesetzt; es gilt der Playwright-Standard (die Hälfte der Kerne). Vermutung zu den Werten:
`ubuntu-latest` und `windows-latest` haben 4 vCPU, also 2 Worker; `macos-15` (arm64) hat 3 vCPU, also 1 Worker, was zum Kommentar
`ui-e2e.yml:50` „auf einem Worker“ passt. Global gilt `retries: CI ? 1 : 0` (`playwright.config.ts:44`); keine der betroffenen
Dateien setzt eigene Retries.

**Budgets und Kurzfristen in der normalen Suite (laufen heute unter Last):**

| # | Datei:Zeile | Test | Grenze | Spec-ID | Herkunft der Grenze | Funktionale Prüfungen im selben Test | Vorschlag |
|---|---|---|---|---|---|---|---|
| P1 | `beta/n04-live.spec.ts:74` (Kurzfrist) | „5000 fixture URLs: live HTML, retained details, pause/resume, completed file through Recent after restart“ (`:17`) | Inlinks/Outlinks/Inlinks je ≤ 1000 ms sichtbar | UI-018/016/030/032/033/145/124, CRAWL-126 | **Testannahme.** UI-145 nennt 150 ms für die erste Seite, gemessen im Release-Build auf Referenzhardware (05-ui.md:1935; 07-performance.md:5). | viele: Live-HTML, Pause/Fortsetzen, Analyse, Recent nach Neustart; der Test läuft bis zu 960 s | **teilen:** neuer Test `@zeitbudget` bis Zeile 77 (Crawl > 200 URLs, drei Tab-Wechsel mit 1000 ms, Anhang `live-latencies-ms`), danach Abbruch. Im Haupttest prüft `:74` denselben Inhalt mit der Seitenfrist (10 s). Keine Erwartung geht verloren. |
| P2 | `beta/control.spec.ts:56` | „pause and stop lock immediately and a stopped paused crawl cannot resume“ (`:6`) | Klick bis „Resume“ aktiv ≤ 3000 ms (Pause künstlich +500 ms) | UI-003, CRAWL-126 | **Testannahme**; 05-ui.md:246 sagt nur „sofort“, ohne Zahl | Sperrzustände, „Stopped“, kein Fortsetzen | ganz in die Spur (60 s) |
| P3 | `beta/preferences.spec.ts:67` | „theme and language reach both open windows within 200 ms“ | ≤ 200 ms je Fenster | UI-120, UI-121 | **teils:** Theme wörtlich, 05-ui.md:1740 „ohne Neustart in ≤ 200 ms auf alle offenen Fenster“. Für die Sprache nennt die Spec keine Zahl. | `lang`/`data-theme` in beiden Fenstern | ganz |
| P4 | `beta/detail-during-crawl.spec.ts:80` | „detail pages survive writes between opening and reading; External stays responsive“ | `externalMs` < 300 | UI-030/032/033/035/036/142/143/145 | **Testannahme** | Stale-Wiederöffnen, vier Detailansichten | ganz (die Messschleife ist zugleich die Stale-Prüfung) |
| P5 | `mcp/bridge.spec.ts:252–253` | „autostart survives a real app restart and a busy port produces a visible failure“ (`:236`) | sichtbar bis 401 ≤ 2000 ms | OUT-285 [P1] | **wörtlich**, 06-output-ops.md:2788 „≤ 2 s nach Erscheinen des Hauptfensters erreichbar“ | Neustart, belegter Port mit Hinweis | ganz |
| P6 | `mcp/bridge.spec.ts:32` (Hilfsfunktion `status`, 12 Aufrufe) (Kurzfrist) | „real HTTP sessions update status within a second, reject unauthorized requests and expire after ten minutes“ (`:202`), dazu `:254`/`:258` aus P5 | Statuswechsel ≤ 1000 ms | OUT-285, AGENT-002 | **wörtlich**, 06-output-ops.md:2789 „Jeder Zustandswechsel erscheint ≤ 1 s danach“ | 401/403, zwei Clients, Ablauf nach 10 min (der Test läuft 660 s) | ganz (siehe E-6) |
| P7 | `viz/viz.spec.ts:266–267` | „„Daten geändert – Aktualisieren“ erscheint innerhalb von 2 s; …“ | < 2000 ms | UI-090 | **wörtlich**, 05-ui.md:1401 „innerhalb von 2 s“ | kein Neuladen vor dem Klick, Transform bleibt | ganz |
| P8 | `settings/settings.spec.ts:37` (Kurzfrist) | „System folgt dem Betriebssystem-Theme zur Laufzeit“ | 1000 ms | UI-120 | **wörtlich**, 05-ui.md:1741 „innerhalb von 1 s, ohne Neustart“ | Einstellung `system` | ganz |
| P9 | `settings/bridge-protocol.spec.ts:42` (Kurzfrist) | „Theme-Wechsel im Kern erreicht ein geöffnetes Fenster ohne Neuladen (settingsChanged)“ | 1000 ms | UI-120 | **Testannahme**, und laxer als die Spec (05-ui.md:1740: ≤ 200 ms), siehe E-1 | Ereignisweg | ganz |
| P10 | `beta/shift-range-live.spec.ts:50`, `:59` (Kurzfrist) | „Shift+click and Shift+arrow extend the selection at 300 URL/s“ | 2000 ms je Klick, 3000 ms für 12 × Pfeil | UI-012, UI-018 | **Testannahme** | Auswahl wächst während des Crawls | ganz |
| P11 | `sidebar-chart/sidebar-chart.spec.ts:305` | „selection to drawn chart: median of 20 selections (indication, server)“ | Median ≤ 200 ms | UI-102 | **wörtlich**, 05-ui.md:1569, dort aber „Referenzhardware“ | reine Messung | ganz |
| P12 | `alpha/acceptance-overview-end.spec.ts:153`, `:169`, `:190` | drei Tests „… Completed appears without delay …“ | `PROMPT_MS` = 1500 (`:25`) | UI-018, UI-061, UI-062 | **Testannahme**; die Spec sagt „wird nicht gewartet“ bzw. „längstens 3 s nach dem Endsignal“ (05-ui.md:485) | exakte Werte beim Erscheinen von „Completed“ | alle drei ganz |
| P13 | `acceptance/livedetail-detail.spec.ts:248` (+ `:216`) | „switching the selection shows the new URL's Inlinks and Outlinks and never rows of the previous URL“ | `firstNewMs` < 3000 × Rechnerfaktor; Vorbedingung Tastendruck < 800 ms | UI-032/033/142/145 | **Testannahme**, im Kommentar `:245–247` benannt | keine veralteten Zeilen, Outlinks, URL Details | ganz (120 s) |
| P14 | `acceptance/livedetail-detail.spec.ts:296` | „holding an arrow key leads to few detail requests and ends on the focused URL“ | Vorbedingung 8 Tastendrücke < 800 ms | UI-145, UI-012 | **Testannahme**, abgeleitet aus der Entprellung (05-ui.md:1931) | Entprellung (< 8 Abfragen), Endfokus | ganz |
| P15 | `sidebar-chart/perf.spec.ts:54` | „gen-ui-large: selection to drawn chart, median of 20 selections“ | Median ≤ 200 ms | UI-102 | **wörtlich**, 05-ui.md:1569 | reine Messung; ohne `OS_V01_LARGE` übersprungen | ganz (der Tag ändert nichts am Opt-in) |

Zählung: 15 Fundstellen in 17 Tests (P12 umfasst drei Tests). Grenze wörtlich aus der Spec: P5, P6, P7, P8, P11 und P15, also 6.
Teils: P3. Testannahme: P1, P2, P4, P9, P10, P12, P13 und P14, also 8 Fundstellen in 10 Tests. P15 läuft nur mit Opt-in
(`OS_V01_LARGE`), steht aber im Hauptprojekt.

**Bereits in einer eigenen Spur oder ausgenommen:**

| Datei:Zeile | Grenze | Spec | Spur heute |
|---|---|---|---|
| `viz/perf.spec.ts:78/80/87/90/119/120` | UI-146: erstes Bild ≤ 2 s, Layout ≤ 10 s, ≥ 30 fps, Auf- und Zuklappen ≤ 200 ms (je × `SLACK` = 2); SVG ≤ 5 s ohne `SLACK` | wörtlich, 05-ui.md:1947–1950 | `<engine>-perf`, `mode: "serial"` |
| `acceptance/livedetail-live.spec.ts:117/118` | Lag ≤ 1000 ms | wörtlich, 05-ui.md:484 | `<engine>-lag` (nur mit `OS_E2E_LAG=split`), sonst Hauptprojekt |
| `acceptance/livedetail-detail.spec.ts:143` | Lag ≤ 3000 × Rechnerfaktor | Testannahme | wie oben |
| `acceptance/livedetail-budget.spec.ts:131/132` | Median ≤ Basis × 1,10 | Faktor wörtlich, 05-ui.md:1967 | `<engine>-nightly` |
| `grid/grid.gate.ts:104` | ≥ 55 fps, Frame ≤ 50 ms | wörtlich, 05-ui.md:1872 | eigene Konfiguration, nur mit `OS_GRID_STRICT_BUDGETS=1` |

**Wartepunkte, kein Budget (bleiben):**
- `sidebar/sidebar.spec.ts:117` und `sidebar-chart.spec.ts:254`: je 1 s innerhalb von `toPass()`.
- `livedetail-budget.spec.ts:63` (5 s) und `detail-during-crawl.spec.ts:33` (15 s).
- `b4-enter.spec.ts:116–123`: Diagnose mit `Promise.race` 3 s.
- `mcp/bridge.spec.ts:226f`: echte Ablaufzeit von 10 min.
- `sidebar-chart/live.spec.ts:77` (150 s) und `alpha/support.ts:34` (25 min).
- Die Escape-Specs (`*/acceptance-dialog-escape.spec.ts`, `config/escape-topmost.spec.ts`) nutzen `Date.now()` nur für `page.clock.pauseAt`.

**Raten** (`alpha/crawl-control.spec.ts:142/145/162`, ≤ 10 bzw. ≤ 4 Ticks je Sekunde) sind Obergrenzen einer Ereignisrate, keine
Dauer. Unter Last wird es eher weniger Ticks geben, also bleiben sie im Hauptlauf.

**Grenzfall `beta/overview.spec.ts:8`** („overview retains its last response during crawl updates and after resume“): Eine eigene
Zeitgrenze gibt es nicht. Die Polls an `:45`, `:59` und `:63` nutzen die globale Erwartungsfrist von 5 s (`playwright.config.ts:47`)
bei einem Crawl mit 2 URL/s. Nach dem Fortsetzen müssen vier weitere URLs in Tabelle und Overview stehen; das braucht etwa 2 s, es
bleiben rund 3 s Puffer. Faktisch ist das ein Ratenbudget. Siehe E-4.

**`polish/layout.spec.ts:12`** (A02-05): keine Zeitprüfung. Der Test wartet in `crawledWithSelection` bis zu 30 s auf „Completed“
(`polish/support.ts:38`) unter dem Testlimit von 30 s (`playwright.config.ts:46`). Das ist kein Budget, die Spur hilft hier nicht.
Vermutung: Crawl plus Viewport-Schleife stoßen unter Last an das 30-s-Testlimit. Das muss am Fehlerlog geprüft werden; in Phase 1
habe ich es nicht belegt.

### 2.2 Vitest (`apps/desktop/src/**/*.test.ts(x)`)

| Datei:Zeile | Grenze | Spec | Herkunft |
|---|---|---|---|
| `src/features/viz/model/render.test.ts:80` | SVG-Export < 5000 ms | UI-146 | wörtlich (05-ui.md:1950) |
| `src/features/viz/model/force.test.ts:92` | Layout < 10 000 ms, aber mit 2 000 statt 10 000 Knoten | UI-146 | Zahl wörtlich (05-ui.md:1947), Größe abweichend |
| `src/features/viz/model/force3d.test.ts:99` | < 2000 ms je Schritt (10 000 Knoten) | UI-098, UI-146 [M3] | Testannahme |

28 Dateien nutzen Fake-Timer. Das ist kein Budget; dazu gehören auch die `Date.now()`-Vergleiche in
`acceptance-overview-end*.test.tsx`. Vitest läuft heute mit `--maxWorkers=2` (`apps/desktop/package.json:12`), und zwar im Job
`ci` (Schritt „vitest“, `ci.yml:199`) sowie in `spec-coverage-m2.yml:110`.

### 2.3 Rust (`crates/*/tests`, `crates/*/src` mit `#[cfg(test)]`, `apps/desktop/src-tauri/tests`)

Zuordnung der Crates zu den CI-Schritten:
- **macOS** (`ci.yml`): Teil 1 nur `os-app` (`:257`), Teil 2 der ganze Workspace ohne `os-app`, einschließlich `openspider-desktop`
  (`:277`).
- **Windows**: Job `ci` alles außer `os-analyze`, `os-app`, `os-export` und `os-ai` (`:255`); diese vier laufen in `ci-tests-b` (`:431`).
- **linux-core**: der Workspace ohne `openspider-desktop` (`scripts/ci/linux-core.sh:189`).
- **spec-coverage** (`ci.yml:555/558`, macOS) und `spec-coverage-m2.yml:99` (Linux): der Workspace ohne `openspider-desktop`.

Ein `cargo test` führt die Testprogramme nacheinander aus. Innerhalb eines Programms laufen die Tests parallel, mit so vielen
Threads wie Kerne.

**Zeitbudgets mit Wanduhr, die heute in jedem Lauf mitlaufen (74 Testfunktionen):**

| Crate (CI-Schritt macOS / Windows) | Datei:Zeile – Test (gekürzt) | Grenze | Spec-ID | Herkunft |
|---|---|---|---|---|
| os-analyze (Teil 2 / ci-tests-b) | `tests/segments_rules.rs:237` reassign_one_hundred_thousand_urls_within_spec_budget | < 5 s | CRAWL-134 | wörtlich 01-crawl.md:1951 |
| | `tests/n26_hreflang_plans.rs:150` hreflang_tab_counts_… | < 10 s | UI-147, UI-145 | Testannahme |
| | `tests/fix_wal_checkpoint.rs:67` final_checkpoint_waits_at_most_briefly_… | < 2 s | CRAWL-141, CRAWL-126 | Testannahme (Spec 01-crawl.md:2022: 100 ms) |
| | `tests/tab_response_codes.rs:600` a_closed_loopback_port_is_connection_refused | < 10 s | ONPAGE-054 | Testannahme |
| os-store (Teil 2 / ci) | `tests/view_cache_roundtrip.rs:112` busy_writer_never_delays_… | < 250 ms | UI-142 | Testannahme |
| | `tests/pause_merge.rs:40` a_reader_holding_a_snapshot_delays_… | ≤ 300 ms | CRAWL-126 | Testannahme (Spec 01-crawl.md:1817: 100 ms) |
| | `tests/pause_merge.rs:87` a_cancelled_merge_returns_without_merging | < 300 ms | CRAWL-126 | Testannahme |
| | `src/writer.rs:1797` checkpoint_within_waits_for_the_deadline_… | < 3 s (≥ 300 ms) | CRAWL-126 | Testannahme |
| | `src/writer.rs:1825` the_bounded_handler_gives_up_at_once_… | < 1 s | CRAWL-126 | Testannahme |
| os-parse (Teil 2 / ci) | `tests/custom_search_regions.rs:287` pathological_regex_is_bounded_… | < 2 s | INTEG-028 | wörtlich 04-custom-integrations.md:570 |
| os-export (Teil 2 / ci-tests-b) | `tests/pipeline_m2.rs:240` cancellation_removes_partial_files_… | < 2 s | OUT-010 | wörtlich 06-output-ops.md:170 |
| | `tests/report_cookies_m2.rs:209` cancellation_during_cookie_aggregation_… | < 2 s | OUT-010, OUT-111 | wörtlich 06-output-ops.md:170 |
| | `tests/links_detail.rs:177` fifty_thousand_urls_are_streamed | < 60 s | OUT-021 | Testannahme |
| os-fetch (Teil 2 / ci) | `src/rate.rs:203` first_request_is_not_delayed | < 500 ms | CRAWL-113 | Testannahme |
| | `tests/http_fetch.rs:577` response_timeout_aborts_after_the_configured_time | 600–1500 ms | CRAWL-095, CRAWL-013 | Testannahme |
| | `tests/http_fetch.rs:636` trickling_body_is_cut_off_… | 600–1500 ms | CRAWL-095 | Testannahme |
| | `tests/http_fetch.rs:645/655` response_time_includes_the_server_delay | 300–1000 ms; < 150 ms | CRAWL-022 | Testannahme |
| | `tests/http_fetch.rs:688/690` throttling_wait_is_not_part_of_the_response_time | < 400 ms | CRAWL-022, CRAWL-113 | Testannahme (Spec 01-crawl.md:531: 100 ms) |
| | `tests/http_status.rs:232` redirect_response_time_covers_only_its_own_request | < 100 ms | CRAWL-022 | wörtlich 01-crawl.md:539 |
| os-testsite (Teil 2 / ci) | `tests/synthetic.rs:190` slow_pages_respect_delay | robots.txt < 100 ms | – | Testannahme |
| os-loadtest (Teil 2 / ci) | `src/sink.rs:188` every_batch_takes_at_least_the_delay_… | < 30 ms | PERF-003 | Testannahme |
| | `src/sink.rs:215` the_factory_wraps_the_real_sqlite_sink_… | < 40 ms | PERF-003 | Testannahme |
| os-engine (Teil 2 / ci) | `tests/lifecycle_hook.rs:114` the_hook_runs_within_a_second_of_the_regular_end_… (`#[tokio::test]`, Wanduhr) | Hook ≤ letztes Abrufende + 1 s | CRAWL-141 | wörtlich 01-crawl.md:2025 „innerhalb von 1 s“ |
| | `tests/perf_backpressure.rs:122` a_slow_store_throttles_the_crawl_… | Stillstand < 5 s | PERF-003 | Testannahme, strenger als die Spec (07-performance.md:28: 30 s) |
| | `src/writer_thread.rs:1229` an_idle_writer_writes_counted_pages_on_request_… | < 100 ms | PERF-005, UI-018 | Testannahme |
| | `src/writer_thread.rs:1348` a_backlog_remainder_is_written_… | < 3,5 s | PERF-005 | Testannahme |
| os-cli (Teil 2 / ci) | `tests/cli_basics.rs:215` invalid_names_are_rejected_… | < 1 s (mit Prozessstart) | OUT-203, CRAWL-135 | wörtlich 06-output-ops.md:1981 |
| | `tests/cli_load.rs:436` a_second_sigint_within_five_seconds_… | < 2 s | OUT-228, OUT-204, CRAWL-135 | Testannahme (Spec: „sofort“) |
| | `tests/run_task_cli.rs:453` the_cancel_marker_aborts_within_ten_seconds_… | < 10 s | OUT-171 | wörtlich 06-output-ops.md:1726 |
| | `tests/linux_server.rs:247` a_command_that_needs_a_secret_reports_an_error_… | < 5 s | OUT-273 | Testannahme |
| os-integrations (Teil 2 / ci) | `tests/ga4_api.rs:973` selection_changes_are_debounced_into_one_check | 450–800 ms | INTEG-101 | Testannahme (Spec 04-custom-integrations.md:1241: 500 ms) |
| os-app (Teil 1 / ci-tests-b) | `tests/ops_cancel.rs:212`, `tests/pool_read.rs:167` (über `runtime_common.rs:84/88`) | Median < 100 ms; Ausreißer < 1 s | UI-141 | teils (100 ms wörtlich 05-ui.md:1888) |
| | `tests/b4_unreach.rs:193/211/232/257` (4 Tests) | < 2 s nach Abrufende | UI-019, CRAWL-128 | wörtlich 05-ui.md:503 |
| | `tests/acceptance_startfix.rs:521/555` (2 Tests) | < 2 s | UI-019, CRAWL-128 | wörtlich 05-ui.md:503 |
| | `tests/acceptance_d05_app.rs:1052` c_crawl_end_without_stop_drains_the_queue | Statusabfrage ≤ 500 ms | AI-020, CRAWL-128/141, UI-018 | wörtlich 08-ai.md:893 |
| | `tests/ai_run_session.rs:142/174` crawl_end_reports_completed_at_once_… | ≤ 500 ms | AI-020, CRAWL-141, UI-018 | wörtlich 08-ai.md:893 |
| | `tests/cmd_detail_ext_service.rs:253/258` source_one_mb_and_diff_… | < 300 ms; < 1 s | UI-041, UI-145 | wörtlich 05-ui.md:1936 |
| | `tests/cmd_detail_ext_service.rs:726` five_hundred_character_measurement_fits_one_frame | Median < 16 ms | UI-037, UI-038 | wörtlich 05-ui.md:634 |
| | `tests/quit_cmd_lifecycle.rs:70` quit_cancel_keeps_engine_running_… | < 3 s | CRAWL-126, UI-001 | wörtlich 01-crawl.md:1827 |
| | `tests/update_network.rs:175` five_second_timeout_and_offline_attempts_… | < 7 s (≥ 4 s) | OUT-250 | Testannahme (Spec: Timeout 5 s) |
| | `tests/cmd_view_session.rs:463/472` slow_builds_run_as_cancellable_operations_… | < 100 ms | UI-141, UI-142 | teils (Abbruch wörtlich 05-ui.md:1888) |
| | `tests/pause_merge.rs:132` resume_right_after_the_ack_cancels_the_merge_… | ≤ 3 s | CRAWL-126 | wörtlich 01-crawl.md:1827 |
| | `tests/pause_merge.rs:195/221` reveal_waits_for_the_merge_only_within_its_budget | ≤ 3 s; < 1 s | CRAWL-126 | Testannahme, laxer als die Spec (01-crawl.md:1828: 2 s) |
| | `tests/beta_n04.rs:143/207` synthetic_5000_live_details_… | < 1 s je Ansicht; < 5 s | CRAWL-126, UI-124 | Testannahme |
| | `tests/ai_run_quit.rs:22`, `tests/ai_run_app.rs:252/276`, `tests/acceptance_d05_quit.rs:97/131`, `tests/suggest_run_app.rs:278/330` (7 Tests) | ≤ 3 s | AI-020, AI-071, CRAWL-126 | wörtlich (08-ai.md:857 → 01-crawl.md:1827) |
| | `tests/cmd_segment_commands.rs:170` sidebar_and_automatic_new_url_assignment_… | ≤ 1 s | UI-020, CRAWL-134 | wörtlich 01-crawl.md:1952 |
| | `tests/b4_lagfix2.rs:271` in_a_running_crawl_a_table_total_contains_… | ≤ 1 s | UI-018 | wörtlich 05-ui.md:484 |
| openspider-desktop (Teil 2 / ci) | `tests/window_flush.rs:91/111`, `tests/acceptance_fix_e2e_races_window.rs:67/109/132/149/233/256/309/318/333/344/358/389/418/431`, `tests/acceptance_fix_e2e_races_window_r2.rs:47` (16 Tests) | < 500 ms bis < `UPPER` (4,5 s) | UI-125, OUT-222 | Testannahme (Spec 05-ui.md:1791: „spätestens nach 3 s“; `UPPER` = 3 s plus Toleranz) |

Zählung: 74 Tests (os-app 27, openspider-desktop 16, os-fetch 6, os-store 5, os-analyze 4, os-engine 4, os-cli 4, os-export 3,
os-loadtest 2, os-parse 1, os-testsite 1, os-integrations 1). Wörtlich 29, teils 3, Testannahme 42. Keiner trägt `#[ignore]`.
Alle haben neben dem Budget weitere funktionale Prüfungen.

**Bereits `#[ignore = "Benchmark …"]` (28 Budget-Tests, bleiben unverändert):** Sie laufen über
`scripts/bench/run_ignored_benchmarks.sh` und verwandte Skripte mit `--ignored --release --test-threads=1`, also schon ohne Last.
Beispiele: `os-analyze/tests/near_dup_scale.rs`, `view_session_large.rs`, `aggregates_benchmark.rs`; `os-store/tests/bench_writer.rs`,
`registry_performance.rs`; `os-engine/tests/lifecycle_pause.rs:690`, `lifecycle_list.rs:219`, `perf_store.rs`;
`os-fetch/tests/http_status.rs:244/261`; `os-export/tests/pipeline_perf.rs`, `links_bench.rs`. Insgesamt tragen 46 Tests diese
Kennzeichnung, 28 davon mit einer Zeitprüfung.

**Grenzfälle** (Hängeschutz mit enger Grenze, der faktisch eine Reaktionszeit misst; etwa 45 Stellen). Davon mit **wörtlicher
Spec-Grenze**:
- `os-analyze/tests/segments_rules.rs:389` (1 s, 01-crawl.md:1952)
- `os-app/tests/cmd_viz_snapshots.rs:137/440` (2 s, 05-ui.md:1401)
- `os-app/tests/cmd_config_runtime.rs:394` (2 s, 01-crawl.md:1608)
- `os-app/tests/cmd_mcp_service.rs:85/334` (2 s, 06-output-ops.md:2788)

Weitere mit Testannahme:
- „App innerhalb von 1 s abgebaut“ in `acceptance_maintenance_teardown*.rs`
- `tokio::time::timeout(1–3 s).expect(…)` als Beleg für „blockiert nicht“ (`beta_n04.rs`, `session_feed.rs:314`,
  `os-mcp/tests/m2_http.rs:322`, `os-ai/tests/run_queue.rs:459` u. a.)
- Fristen im Produkt, die Tests übergeben (`os-analyze/tests/search_rules.rs`: `Instant::now() + 2 s`)

Siehe E-3.

**Wartepunkte** (etwa 83, bleiben): z. B. `acceptance_resume.rs` in os-cli und os-mcp (20–60 s), `acceptance_d05_*` (60–120 s),
`cmd_view_session.rs:66` (20 s), `bg_checkpoint.rs:46` (20 s). **Mindestdauer, Rate oder simulierte Zeit** (etwa 87, bleiben):
z. B. `core_sim.rs:80` (≤ 5,2 s, aber `start_paused`), `rate.rs` und `robots/gate.rs` mit virtueller Uhr, `os-ai/tests/limits_*.rs`.

Konventionen heute:
- Es gibt kein nextest und keine `.config/nextest.toml`.
- Es gibt keinen Schalter wie `OS_STRICT`.
- Die Dateinamen der Benchmarks sind uneinheitlich (`bench_*`, `*_benchmark`, `perf_*`, `*_scale`, `*_large`).
- Regel 8 in `docs/plan/M1.md:49` verlangt „Wanduhr-Messungen gibt es nur als `#[ignore]`-Benchmarks“; die 74 Tests oben
  weichen davon ab.

## 3 Ist-Zustand der Perf-Spur

- **Definition:** `playwright.config.ts:9` `PERF = /viz[\\/]perf\.spec\.ts$/`. Projekt `<engine>-perf` mit `testMatch: PERF` und
  `dependencies: [engine.name]` (`:32`). Das Hauptprojekt ignoriert die Datei (`:20`). In der Datei gilt
  `test.describe.configure({ mode: "serial", timeout: 90_000 })` (`viz/perf.spec.ts:28`). Ein Worker-Limit auf Projektebene gibt es
  nicht; serielle Ausführung entsteht nur durch den Modus innerhalb der Datei, weil das Projekt genau eine Datei hat.
- **ui-e2e.yml:** In den geteilten Jobs läuft nur das Hauptprojekt (`:221`). Danach folgt der Schritt „E2E-A Laufzeitbudgets
  (Shard)“ (`:228–235`), und zwar nur, wenn `matrix.perf` gesetzt ist: `macos-webkit-1` (`:68`), `windows-chromium-1` (`:89`) und
  `linux-chromium-1` (`:105`). Er läuft mit `--project=<engine>-perf --no-deps` und einem Schrittlimit von 10 min. Daraus folgt:
  - Die Budgets laufen im selben Job nach der Suite des Shards, als eigener Playwright-Aufruf. Es läuft also keine zweite
    Playwright-Instanz parallel.
  - Der Schritt hat keine Bedingung `!cancelled()` (`:229` nur `if: matrix.perf`). Ist der Hauptschritt rot, wird UI-146 in
    `ui-e2e` **übersprungen**.
  - **Linux-WebKit hat kein `perf: true`** (`:114–125`). UI-146 läuft in `ui-e2e` also nie unter Linux-WebKit.
- **spec-coverage-m2.yml:** Dasselbe Muster im ersten Shard jeder Engine und Plattform, hier mit `!cancelled()` (`:291`). Zusätzlich
  gilt `OS_VIZ_FPS_ADVISORY` für Linux-WebKit (`:220–233`, `:297`). Die JUnit-Datei `playwright-m2-perf.xml` geht in die Abdeckung ein
  (`:373`).
- **Mac mini (`gate.sh`, gelesen):** Der Schritt `PW` führt `npm run -w apps/desktop e2e -- --workers=1` aus, also alle Projekte
  ohne `--project`, einschließlich `-perf` über die Abhängigkeit. Danach folgt
  `OS_VIZ_STRICT_BUDGETS=1 step STRICT … --project=chromium-perf --project=webkit-perf --no-deps --workers=1`. Laut
  `docs/release/checkliste-release.md:6` ist dieser strenge Lauf der verbindliche Beleg je Kandidat.
- **Hart oder nur Hinweis:** In der CI sind die UI-146-Budgets **hart, aber mit Faktor `SLACK` = 2**. Das gilt für das erste Bild,
  das Layout, die fps (≥ 15) und das Auf- und Zuklappen; das SVG-Budget (5 s) gilt ohne Faktor (`viz/perf.spec.ts:12–14`, `:78–120`).
  Die fps-Grenze ist nur in `spec-coverage-m2` unter Linux-WebKit ein Hinweis. `OS_VIZ_STRICT_BUDGETS=1` setzt nur der Mini, kein
  Workflow (geprüft per `grep` über `.github/workflows`).
- **Ohne parallele Last?**
  - Ja, was andere Tests betrifft: Der Schritt ist eine neue Playwright-Instanz und läuft nach dem Ende der Suite.
  - Es gibt aber zwei Einschränkungen. Erstens startet der neue Aufruf einen **neuen Vite-Dev-Server** (`webServer`,
    `reuseExistingServer: false` in CI, `:56–61`). Vite übersetzt Module beim ersten Aufruf, also während der ersten Messung.
    Vermutung, nicht gemessen: Das erste Bild von UI-146 enthält diese Übersetzung. Zweitens können Kindprozesse der Suite
    (`os-app-bridge`, `os-testsite`) nach roten Tests weiterlaufen. Das ist eine Vermutung; nach Abbrüchen auf dem Mini ist so
    etwas belegt (Notiz vom 23.11.).
  - Die **Lag-Jobs** (`*-lag`, `ui-e2e.yml:129–152`) führen ihre zwei Tests mit der Standardzahl an Workern aus, unter Linux und
    Windows vermutlich 2. Die beiden Lag-Messungen (UI-018, ≤ 1 s) laufen dort also **gleichzeitig** und belasten sich gegenseitig.
- **Geteilter GitHub-Runner:** Ein gehosteter Runner ist je Job eine eigene VM; andere Jobs laufen nicht darin. Last entsteht nur durch
  die eigenen Schritte. Ein serieller Schritt im selben Job ist darum grundsätzlich ausreichend. Nicht beseitigen lässt sich Last auf
  dem Wirt der VM (andere VMs, Drosselung). Das ist eine Vermutung, die zu den Beobachtungen passt („in 24 Stunden wiederholt“);
  dagegen hilft nur die Wiederholung (`retries: 1`). Für Playwright empfehle ich trotzdem einen **eigenen Job**, aus drei Gründen:
  Die vier `*-lag`-Jobs gibt es schon (also keine zusätzlichen Einrichtungszeiten), das Schrittlimit der Shards bleibt unberührt,
  und es bleiben keine Prozesse der Suite übrig. Für Rust reicht ein serieller Schritt im selben Job, denn ein eigener Job müsste den
  Workspace neu bauen (20–40 min).

## 4 Entwurf Phase 2

### 4.1 Playwright

1. **Kennzeichnung per Tag, nicht per Datei.**
   - Jeder Budget-Test erhält `{ tag: "@zeitbudget" }`, z. B. `test("…", { tag: "@zeitbudget" }, async …)`, bzw. die Gruppe
     `test.describe(…, { tag: … })`. Titel, `// spec:`-Kommentare und Dateien bleiben gleich, Hilfsfunktionen müssen nicht umziehen.
   - Die Abdeckung liest nur den Titel (`crates/os-parity/src/coverage/frontend.rs:133`, `title()`); in Phase 2 ist mit einem
     Parser-Test zu belegen, dass ein zweites Argument `{ tag }` daran nichts ändert.
   - Begründung gegen eigene Dateien (`*.budget.spec.ts`): In P2–P15 müsste fast jeder Test mitsamt Hilfsfunktionen umziehen. Das
     wären rund 13 Dateien mit Helfer-Exporten und großen Diffs ohne fachlichen Gewinn.
2. **Projekte** (`apps/desktop/playwright.config.ts`):
   - `<engine>-perf` bleibt beim Namen, damit `gate.sh`, `checkliste-release.md:6` und die Workflow-Schritte gültig bleiben. Es wird
     `testMatch: /\.spec\.ts$/`, `grep: /@zeitbudget/`, `workers: 1` (Projekt-Limit, gibt es in Playwright 1.64.1,
     `TestProject.workers`) und `dependencies: [engine]` wie heute.
   - `viz/perf.spec.ts` erhält ebenfalls den Tag; die Sonderregel `PERF` entfällt.
   - Das Hauptprojekt bekommt `grepInvert: /@zeitbudget/`.
   - Die beiden Lag-Tests erhalten den Tag. `OS_E2E_LAG`, `LAG`, `LAG_FILES` und das Projekt `<engine>-lag` entfallen; die Lag-Tests
     laufen dann überall in der Spur, auch lokal und in `spec-coverage-m2`. Damit wechseln sie in `spec-coverage-m2` aus dem
     Hauptlauf in den seriellen Schritt. Kein Test entfällt, keiner läuft doppelt.
3. **Aufwärmen gegen den kalten Vite-Server:**
   - Eine Worker-Fixture mit `auto: true` in `e2e/support/zeitbudget.ts` lädt einmal je Worker `/` und die Einstiegsseiten
     (Visualisierung, Einstellungen), bevor der erste Budget-Test misst. Bei einem Worker geschieht das einmal je Lauf.
   - Die Budget-Tests importieren `test` aus dieser Datei. Ausnahme: Dateien, die schon eine eigene Fixture haben
     (`alpha/fixture.ts`); dort wird dieselbe Fixture ergänzt.
4. **Teilen statt ganz verschieben** nur bei P1 (`n04-live`, 960 s Laufzeit, das Budget betrifft nur die erste Minute). Der neue
   Budget-Test enthält die Schritte bis `:77`. Im Haupttest entfällt an `:74` nur `{ timeout: 1000 }`; die Inhaltsprüfung bleibt
   mit der Seitenfrist von 10 s. Alle anderen Tests ziehen ganz in die Spur und laufen dort mit allen funktionalen Prüfungen. Die
   Spur blockiert (E-2), also geht keine Erwartung verloren.
5. **CI `ui-e2e.yml`:**
   - Die Jobs `macos-webkit-lag`, `windows-chromium-lag`, `linux-chromium-lag` und `linux-webkit-lag` werden zu
     `*-zeitbudget` (`matrix.budget: true`). Befehl: `npm run -w apps/desktop e2e -- --project=<engine>-perf --no-deps --workers=1`.
   - Der Schritt „Laufzeitbudgets (Shard)“ und `perf: true` in den Shard-1-Jobs entfallen. Die Shards werden dadurch um den Perf-Schritt
     kürzer (heute bis 10 min).
   - Jobgrenze der Budget-Jobs: heute 30 min (`:134` ff.). Geschätzt werden Einrichtung 10–15 min plus Lag seriell 4–8 min,
     UI-146 2–3 min und die neuen Tests 6–10 min, mit P6 (10-min-Ablauf) zusätzlich 11 min. Vorschlag: 60 min Job, 45 min Schritt.
     Das ist eine Jobgrenze, kein Testbudget.
   - Linux-WebKit bekommt damit erstmals UI-146 in `ui-e2e`. Dort gilt dann `OS_VIZ_FPS_ADVISORY=1` wie in `spec-coverage-m2` (E-8).
6. **CI `spec-coverage-m2.yml`:**
   - Der Schritt „Laufzeitbudgets mit JUnit (Shard)“ bleibt im ersten Shard, mit `--workers=1`. Das reicht für die Belege, weil der
     Schritt nach dem Shard und allein läuft.
   - Die Zählung der Belege korrigieren (Nebenbefund N-1).
7. **Retries:** Unverändert `retries: 1` (CI). Eine Wiederholung lockert keine Grenze: Rot ist ein Budget weiterhin, wenn es zweimal
   reißt. Playwright meldet bestandene Wiederholungen als `flaky`. Im Budget-Job soll eine Zeile in der Step-Summary diese Tests nennen,
   damit sie nicht untergehen. Retries auf 0 zu setzen wäre eine Verschärfung und eine eigene Entscheidung (E-2).
8. **Mac mini (`gate.sh`, nur beschrieben):** Keine Änderung nötig. `PW` (`--workers=1`) führt Haupt- und Perf-Projekt aus, und
   `STRICT` nutzt weiter `-perf`. Hinweis: Weil `-perf` vom Hauptprojekt abhängt, überspringt Playwright die Spur im Schritt `PW`,
   sobald ein Haupttest rot ist. `STRICT` (`--no-deps`) führt sie trotzdem aus. Das ist heute schon so und bleibt so.
9. **Sperre wegen `fix/win-start-diag`:** Dieser Zweig ändert `e2e/acceptance/b4-enter.spec.ts`, `e2e/support/bridge.ts`,
   `e2e/fixtures/app.ts` und die Windows-Jobs in `ui-e2e.yml`. Der Entwurf berührt die ersten drei Dateien nicht. `ui-e2e.yml`
   (Windows-Lag-Job und `windows-chromium-1`) wird erst nach dem Merge jenes Zweigs geändert, siehe Reihenfolge in 4.5.

### 4.2 Vitest

- Die drei Budget-Tests ziehen in eigene Dateien `*.zeitbudget.test.ts` neben die Originale.
- `vitest.config.ts` schließt sie in `include`/`exclude` aus.
- Neues Skript `test:zeitbudget`:
  `vitest run --config vitest.zeitbudget.config.ts --no-file-parallelism --maxWorkers=1`.
- CI: ein Schritt nach „vitest“ in `ci.yml` (alle Plattformen) und in `spec-coverage-m2.yml`. Dort mit einer eigenen JUnit-Datei, die
  zusätzlich an `--frontend-junit` geht.
- `CLAUDE.md` nennt dann zusätzlich `npm run -w apps/desktop test:zeitbudget`.

### 4.3 Rust

1. **Kennzeichnung über ein Modul, nicht über den Namen.** Je Datei kommen die Budget-Tests in ein Inline-Modul
   `mod zeitbudget { use super::*; … }`, in Unit-Tests als `mod tests { mod zeitbudget { … } }`. Der Testpfad lautet dann
   `zeitbudget::<name>`.
   - **Warum kein Namenspräfix:** Testnamen werden zitiert, z. B. in `docs/spec/01-crawl.md:1807` (`quit_cancel_keeps_…`) und in
     Berichten. Ein Umbenennen würde Spec-Änderungen nach sich ziehen.
   - **Warum nicht `budget`:** `budget` ist mehrdeutig. Es gibt `os_model::budget` mit eigenen Unit-Tests, deren Pfad mit `budget::`
     beginnt, dazu weitere `*budget*`-Testnamen.
   - `zeitbudget::` kommt heute in keinem Testpfad vor (geprüft per `grep`).
   - Der Spec-Scanner kennt Inline-Module (`crates/os-parity/src/coverage/scan.rs:5`, `:19`); die Zuordnung bleibt.
2. **Hauptlauf:** An jede Stelle, die Tests ausführt, kommt `-- --skip zeitbudget::`.
3. **Budget-Lauf:** `cargo test --locked --no-fail-fast <Ziele> -- zeitbudget:: --test-threads=1`.
   - Damit nicht alle rund 840 Testprogramme nur zum Filtern starten, ermittelt `scripts/ci/zeitbudget-targets.sh` die Ziele. Es
     sucht `mod zeitbudget` und gibt `-p <crate> --test <datei>` bzw. `-p <crate> --lib` aus.
   - Ein Wächter (4.4) prüft, dass die Liste vollständig ist.
   - `cargo test` führt die Programme nacheinander aus. Mit einem Thread läuft also genau ein Test zur Zeit.
4. **Stellen** (der Budget-Schritt kommt jeweils direkt hinter den passenden Hauptschritt):

| Ort | Hauptlauf | Budget-Schritt |
|---|---|---|
| `ci.yml` macOS Teil 1 (`:257`) | `-p os-app -- --skip zeitbudget::` | neuer Schritt „Rust Zeitbudgets, Teil 1 (macOS)“ **vor** „Testprogramme von Teil 1 löschen“ (`:262`), eigene Grenze 15 min |
| `ci.yml` macOS Teil 2 (`:277`) | `--exclude os-app -- --skip zeitbudget::` | „Rust Zeitbudgets, Teil 2 (macOS)“, danach erst die übrigen Schritte; 15 min |
| `ci.yml` Windows `ci` (`:255`) | dto. | „Rust Zeitbudgets (Windows)“ für dieselben Crates; 15 min |
| `ci.yml` `ci-tests-b` (`:431`) | dto. | „Rust Zeitbudgets (Windows, Teil B)“ für os-analyze/os-app/os-export/os-ai; 15 min |
| `scripts/ci/linux-core.sh:189` | `SKIP_ARGS += --skip zeitbudget::` | zweiter Aufruf in `step_test` |
| `ci.yml` `spec-coverage` (`:555`, `:558`) | dto., je Teil | je Teil Budget-Lauf **vor** `drop_test_binaries`, Ausgabe mit `>>` an `out.txt` |
| `spec-coverage-m2.yml:99` | dto. | Budget-Lauf, Ausgabe mit `>>` an `rust-tests.txt` |
| Mini `gate.sh` (nur beschreiben) | `step WS cargo test --workspace --no-fail-fast -- --skip zeitbudget::` | neu `step WSBUDGET cargo test --workspace --no-fail-fast -- zeitbudget:: --test-threads=1` nach `WS` |

5. **Abdeckung:** `os-parity coverage` liest `Running …`- und `test … ok`-Zeilen aus aneinandergehängten Ausgaben
   (`crates/os-parity/src/coverage/results.rs:111–142`). So läuft es schon heute für die zwei macOS-Teile in `spec-coverage`. Wichtig
   ist nur, dass die Budget-Ausgabe in **dieselbe** Datei geht. Mit `--skip` übersprungene Tests erscheinen im Hauptlauf gar nicht,
   also nicht als `ignored`. Deshalb gibt es keine Doppelzählung und keinen Verstoß gegen `--strict`. In Phase 2 ist das mit einem
   Fixture-Test in `os-parity` zu belegen.
6. **Plattenplatz und Aufteilung:**
   - macOS: Der Budget-Lauf nutzt die schon gebauten Programme des jeweiligen Teils; es entsteht kein zusätzlicher Bau. Die Teilung
     in Teil 1 und Teil 2 bleibt.
   - Windows: `ci-tests-b` bleibt, wie es ist, und bekommt nur den zusätzlichen Schritt.
   - Die Schrittgrenzen 20/45 (macOS) und 50 min bleiben. Die Budget-Schritte erhalten eigene Grenzen, die nur Hängern vorbeugen.
7. **Laufzeit:** Schätzung, in Phase 2 zu messen.
   - Seriell kosten die 74 Tests etwa 4–6 min je Plattform: os-app etwa 3–4 min (u. a. `beta_n04` mit 5 000 URLs, die
     KI-Abbruch-Tests mit bis zu 3 s), openspider-desktop etwa 0,5 min (Wartezeiten von 2–4,5 s), der Rest etwa 1 min. Dazu kommt
     der Start der ausgewählten Programme, unter 1 min.
   - Im Hauptlauf liefen diese Tests parallel mit; der Netto-Zuwachs liegt deshalb geschätzt bei **+3–5 min je Plattform-Job**.
   - linux-core und die beiden spec-coverage-Jobs liegen in derselben Größenordnung. Für `spec-coverage` (Limit 120 min, grüne Läufe
     70–82 min) reicht der Puffer.

### 4.4 Regel und Wächter

**Regel für `CLAUDE.md` (ein Satz):** „Ein Test, der eine gemessene Wanduhr-Dauer gegen eine feste Grenze prüft oder eine Erwartung
mit einer Frist von höchstens 3 s stellt, läuft nur in der Zeitbudget-Spur: Playwright mit `{ tag: "@zeitbudget" }`, Vitest als
`*.zeitbudget.test.ts`, Rust im Modul `zeitbudget` (bzw. als `#[ignore = "Benchmark …"]`); Wartepunkte und Prüfungen in simulierter
Zeit bleiben in der normalen Suite.“ Dazu im selben Zug Regel 8 in `docs/plan/M1.md:49` ergänzen: Wanduhr-Budgets sind außer als
Benchmark auch in der Zeitbudget-Spur zulässig.

**Wächter Playwright und Vitest (verlässlich, Aufwand etwa 0,5 Tage):** ein Test in `src/ui/static/` (läuft in `check:static`). Er
durchsucht `e2e/**/*.spec.ts` und `src/**/*.test.ts(x)` nach drei Formen:
1. `toBeLessThan(OrEqual)?(` mit einem Subjekt, das `ms`, `latency`, `elapsed`, `took`, `duration`, `Date.now()` oder
   `performance.now()` enthält;
2. `{ timeout: n }` mit n ≤ 3000 an `expect`, `expect.poll` oder `to…` (nicht `test.setTimeout`);
3. `performance.now()`- bzw. `Date.now()`-Differenzen innerhalb von `expect(…)`.

Ein Treffer ist erlaubt, wenn der umschließende `test(`- bzw. `test.describe(`-Kopf `@zeitbudget` trägt, wenn die Datei auf
`.zeitbudget.test.ts` endet oder wenn die Stelle in einer Ausnahmeliste mit Grund steht. Auf die Liste kämen z. B. die Wartepunkte
mit `toPass()` (`sidebar.spec.ts:117`) und die Hilfsfunktion `mcp/bridge.spec.ts:32`, die nur noch aus getaggten Tests aufgerufen
wird. Indirekte Formen, etwa eine Hilfsfunktion mit kurzer Frist in einer anderen Datei, findet der Wächter nur über die Treffer in
der Hilfsfunktion selbst. Das genügt, weil jede solche Funktion dann auf der Liste stehen muss.

**Wächter Rust (Heuristik, Aufwand etwa 0,5–1 Tag):** ein Test in `os-parity` auf Basis des vorhandenen Scanners (er kennt Module und
`#[ignore]`). Er meldet Testfunktionen außerhalb von `zeitbudget` und ohne `#[ignore = "Benchmark…"]`/`start_paused`, in denen ein
`assert!` einen aus `elapsed()`/`Instant` abgeleiteten Wert mit `<`/`<=` vergleicht. Grenzen dieses Ansatzes: Wartepunkte
(`while … { assert!(start.elapsed() < limit) }`) sehen genauso aus; etwa 83 Stellen müssten in eine Ausnahmeliste, oder die Prüfung
nimmt Schleifenrümpfe aus. Hilfsfunktionen in `*_support/mod.rs` sind nur mit Mühe zuzuordnen. **Empfehlung:** In Phase 2 zuerst
einen Trockenlauf machen. Bleiben außerhalb von Schleifen höchstens etwa 30 Ausnahmen, wird der Wächter blockierend; sonst entfällt
er, und die Regel wird im Fable-Review geprüft (E-7).

### 4.5 Reihenfolge der Umsetzung (kleine Commits)

**Paket B (Rust).** Es kann sofort starten, weil es nichts mit `fix/win-start-diag` teilt.
1. `ci:` Hauptlauf mit `--skip zeitbudget::`, Budget-Schritte und `zeitbudget-targets.sh`, in `ci.yml`, `linux-core.sh` und
   `spec-coverage-m2.yml`. Ohne markierte Tests ändert das nichts am Ergebnis.
2. `test:` `os-parity`-Fixture-Test: Abdeckung mit aneinandergehängter Ausgabe und Modulpfad `zeitbudget::`.
3. Je Crate ein Commit, der die Budget-Tests in `mod zeitbudget` legt. Reihenfolge: zuerst os-engine (der Wackler
   `lifecycle_hook`), dann os-app und openspider-desktop, danach der Rest.
4. Wächter (falls E-7 zustimmt), dann `docs:` Regel in `CLAUDE.md`/`M1.md` und die Beschreibung der `gate.sh`-Änderung für den
   Orchestrator.

**Paket A (UI).** Die Schritte 1–3 können sofort starten, Schritt 4 erst nach dem Merge von `fix/win-start-diag`.
1. `ui:` `playwright.config.ts` mit Tag-Spur, `workers: 1`, Aufwärm-Fixture und dem Wegfall von `-lag`/`OS_E2E_LAG`. Für sich
   genommen ändert der Commit nichts, solange kein Test getaggt ist; die Lag-Tests bekommen im selben Commit ihren Tag.
2. `ui:` Tags je Bereich in eigenen Commits: beta (P1 mit Teilung, P2–P4, P10), mcp (P5, P6), viz (P7), settings (P8, P9),
   sidebar-chart (P11, P15), alpha (P12), livedetail (P13, P14), UI-146 (`viz/perf.spec.ts`).
3. `ui:` Vitest-Spur. Danach der Wächter in `src/ui/static`.
4. `ci:` `ui-e2e.yml` (Budget-Jobs statt `-lag` und Wegfall des Perf-Schritts in den Shards) und `spec-coverage-m2.yml` (`--workers=1`,
   Zählung). Achtung: Zwischen den Schritten 1 und 4 erwartet `ui-e2e.yml` noch `-lag`. Schritt 1 behält deshalb ein Projekt
   `<engine>-lag` als Alias für `@zeitbudget` bei, bis Schritt 4 auf `main` ist; alternativ landen 1 und 4 gemeinsam im selben
   `int/`-Stand.

## 5 Wirkung auf die heute roten Fälle

| Fall | Art | Durch die Spur erledigt? |
|---|---|---|
| `beta/n04-live.spec.ts:17` (Zeilen 70–77, 1000 ms, fünfmal) | Kurzfrist (Testannahme) | **ja**, soweit die Last die Ursache war. Die Messung läuft seriell im Budget-Job. |
| `beta/control.spec.ts:6` (`:56`, ≤ 3000 ms) | Budget (Testannahme) | **ja** |
| `beta/overview.spec.ts:8` (Zähler in 5 s) | Wartepunkt mit Standardfrist, faktisch Ratenbudget | **nur mit E-4.** Sonst bleibt der Test in der Wackler-Liste. |
| `polish/layout.spec.ts:12` | Wartepunkt bzw. Testlimit 30 s, keine Zeitprüfung | **nein**, gehört nicht in die Spur. Ursache ist am Log zu klären. |
| `crates/os-engine/tests/lifecycle_hook.rs:114` (Windows) | Budget mit Wanduhr (wörtlich CRAWL-141) | **ja**, im Schritt „Rust Zeitbudgets (Windows)“. Alternativ simuliert (E-5). |
| `acceptance/b4-enter.spec.ts` (`:534`, `:413`, `:482`, nur `windows-chromium-2`) | Wartepunkt von 5 s auf den Crawl-Start bzw. `crawls.list` | **nein**. Diagnose auf `fix/win-start-diag`; die Dateien dieses Zweigs fasst Paket A vor dessen Merge nicht an. |

## 6 Risiken

- **Last auf dem Wirt der VM** lässt sich auch im eigenen Job nicht abstellen (Vermutung). Ein Budget kann darum vereinzelt weiter
  reißen. Dagegen helfen `retries: 1` und die Flaky-Zeile in der Summary.
- **Funktionale Prüfungen wandern mit** (ganze Tests in der Spur). Das ist nur unbedenklich, wenn die Spur für Merges genauso zählt
  wie die Suite (E-2).
- **Gemischte Stände:** Ohne den Alias aus 4.5 A.4 würden Lag-Tests zwischenzeitlich im Hauptprojekt fehlen und in keinem Job laufen.
- **Abdeckung:** Ein vergessener Budget-Schritt in einem Evidenz-Workflow lässt die Spec-IDs als `open` erscheinen. Das ist laut,
  nicht still, und wird vom Fixture-Test aus 4.5 B.2 und von den Zählungen erfasst.
- **Lokale Läufe:** `cargo test --workspace` aus `CLAUDE.md` führt die Budget-Tests weiter mit Last aus (kein `--skip`). Auf einem
  belasteten Rechner kann das zu Fehlalarmen führen. Vorschlag: Die Pflichtzeile in `CLAUDE.md` bleibt gleich, und ein Hinweis
  erklärt, wie man rote `zeitbudget::`-Tests einzeln seriell nachprüft.

## 7 Umfang Phase 2

| Paket | Dateien | Tests | Aufwand (Bauer) |
|---|---|---|---|
| A `fix-budget-lane-ui` | `playwright.config.ts`, `e2e/support/zeitbudget.ts` (neu), 13 Spec-Dateien (Tags; P1 geteilt), 3 Vitest-Dateien und eine Vitest-Konfiguration (neu), `package.json`, `ui-e2e.yml`, `spec-coverage-m2.yml`, Wächter in `src/ui/static`, `CLAUDE.md` | 17 Tests (dazu `overview.spec.ts`, falls E-4 zustimmt) plus 4 bereits in einer Spur, 3 Vitest | etwa 1–1,5 Tage, dazu ein CI-Lauf je Plattform zum Messen |
| B `fix-budget-lane-rust` | etwa 45 Testdateien in 12 Crates (Modul `zeitbudget`), `ci.yml`, `scripts/ci/linux-core.sh`, `scripts/ci/zeitbudget-targets.sh` (neu), `spec-coverage-m2.yml`, `os-parity`-Test(s), `M1.md`, Beschreibung für `gate.sh` | 74 (dazu bis zu 6 Grenzfälle mit wörtlicher Grenze, falls E-3 zustimmt) | etwa 1 Tag |

Zwei Pakete, weil sie unabhängig sind (`owns` disjunkt bis auf `CLAUDE.md`, das nur B ändert) und weil A wegen `fix/win-start-diag`
später fertig wird. Jedes Paket braucht einen eigenen Testagenten nach der Regel ab beta.4. Wichtig für den Tester: In der Spur
muss jeder getaggte bzw. verschobene Test mit unveränderter Grenze laufen. Er prüft die Grenzen per `git diff --word-diff` auf
unveränderte Zahlen.

## 8 Offene Entscheidungen (jeweils mit Empfehlung)

- **E-1 Grenzen, die nicht aus der Spec stammen** (Playwright 8 Fundstellen und 1 teils, Vitest 1, Rust 42 und 3 teils): Empfehlung: unverändert
  in die Spur und am Test als `// Testannahme` kennzeichnen. Abweichungen von der Spec getrennt klären (Planer bzw. Spec-Klärung),
  nicht in diesem Paket:
  - **Test laxer als die Spec:**
    - `settings/bridge-protocol.spec.ts:42` (1 s statt ≤ 200 ms)
    - `os-app/tests/pause_merge.rs:195` (3 s statt 2 s)
    - `os-analyze/tests/fix_wal_checkpoint.rs:67` (2 s statt 100 ms)
    - `os-store/tests/pause_merge.rs:40` (300 statt 100 ms)
    - `os-fetch/tests/http_fetch.rs:688` (400 statt 100 ms)
    - `os-integrations/tests/ga4_api.rs:973` (800 statt 500 ms)
  - **Test strenger als die Spec:** `os-engine/tests/perf_backpressure.rs:122` (5 s statt 30 s).
  - **Spec nennt keine Zahl:** `control.spec.ts:56` (UI-003 „sofort“).
- **E-2 Blockiert die Spur Merges?** Empfehlung: ja, genauso wie die Suite (Merge-Regel: `int/*` CI grün). In den Rulesets ist heute
  nur `neutral (ubuntu)` Pflicht; die Regel ist also eine Arbeitsregel und keine technische Sperre. Retries bleiben bei 1. Retries auf
  0 erst nach zwei Wochen Messwerten aus der Spur entscheiden.
- **E-3 Grenzfälle in Rust:** Empfehlung: Die sechs Stellen mit wörtlicher Spec-Grenze (siehe 2.3) kommen ebenfalls in die Spur. Die
  übrigen etwa 40 Hängeschutz-Stellen bleiben und ziehen nur nach, wenn sie nachweislich wackeln.
- **E-4 `beta/overview.spec.ts:8`** (Standardfrist 5 s bei 2 URL/s): Empfehlung: den ganzen Test mit Tag in die Spur verschieben. Er
  dauert höchstens 60 s, und die Frist bleibt unverändert.
- **E-5 Simulieren statt verschieben:** `lifecycle_hook.rs:114` widerspricht Regel 8 (M1.md:49 nennt CRAWL-141 ausdrücklich als
  simulierten Fall). Empfehlung: jetzt in die Spur; die Umstellung auf `start_paused` als eigene spätere Aufgabe vorschlagen. Sie ist
  stabiler, ändert aber die Testmechanik.
- **E-6 MCP-Statustest mit 10-min-Ablauf (P6):** Empfehlung: ganz in die Spur. Insgesamt kostet das keine zusätzliche CI-Zeit, weil
  der Test heute in jedem Hauptlauf mitläuft; die Grenze von 1 s bleibt für alle Übergänge einschließlich des Ablaufs. Der Budget-Job
  wird dadurch etwa 11 min länger.
- **E-7 Rust-Wächter:** Empfehlung: Trockenlauf in Phase 2. Blockierend nur bei höchstens etwa 30 Ausnahmen, sonst Prüfung im Review.
- **E-8 UI-146 unter Linux-WebKit in `ui-e2e`:** Heute läuft dort gar kein UI-146. Empfehlung: im Budget-Job mit
  `OS_VIZ_FPS_ADVISORY=1` wie in `spec-coverage-m2`. Ohne diesen Schalter wäre der Job nach heutigem Messstand (11–13 fps bei einer
  Grenze von 15) sofort rot.
- **E-9 Projektname:** Empfehlung: `<engine>-perf` behalten. So bleiben `gate.sh`, die Release-Checkliste und die Gewohnheiten
  gültig; die Bedeutung („Zeitbudget-Spur“) steht im Kommentar der Konfiguration.

## 9 Nebenbefunde (außerhalb des Auftrags, nicht geändert)

- **N-1:** `spec-coverage-m2.yml:389` erwartet 7 `playwright-m2.xml` und 3 `playwright-m2-perf.xml`, die Matrix hat aber 9 Jobs und
  4 mit Perf-Schritt. `spec-coverage.yml:222` erwartet 5 und 1. Im Gate-Modus (`gate=true`) meldet das „Matrix-Belege
  unvollständig“ und endet mit Exit 1, auch wenn alle Belege da sind. Paket A korrigiert die Zählung ohnehin.
- **N-2:** `e2e/a11y/playwright.config.ts` setzt `testDir: ".."`, `workers: 4` und schließt nur `viz/perf` und `visual/` aus. Wer diese
  Paketkonfiguration lokal startet, führt alle Budgets (auch Nightly und Lag) mit vier Workern aus. In der CI wird sie nicht benutzt
  (`grep` über die Workflows). Empfehlung: in Paket A `grepInvert: /@zeitbudget/` ergänzen.
- **N-3:** Der Perf-Schritt in `ui-e2e.yml:229` läuft nicht nach einem roten Hauptschritt (fehlendes `!cancelled()`). Er entfällt mit
  Paket A.
- **N-4:** Die Lag-Jobs messen heute mit zwei Workern gleichzeitig (Vermutung über die vCPU-Zahl, siehe Abschnitt 3). Das erledigt
  Paket A über `workers: 1`.

---

## Phase 2, Paket B (Rust) – umgesetzt am 30.11.2026

Freigabe des Orchestrators vom 30.11.2026: Für E-1 bis E-9 gilt jeweils die Empfehlung. Paket A (UI) startet erst nach dem Merge
von `fix/win-start-diag`.

### B.1 Umbau

- **Verschoben:** 80 Testfunktionen in 48 Dateien. Das sind die 74 Wanduhr-Budgets aus 2.3 und die sechs Grenzfälle mit wörtlicher
  Spec-Grenze (E-3).
  - Die sechs Grenzfälle: `segments_rules.rs` `headless_observer_assigns_new_urls_and_finishes_without_polling_feedback`,
    `cmd_viz_snapshots.rs` `data_changed_notice_arrives_within_two_seconds_and_refresh_rearms_it` und
    `a_closed_event_channel_can_resubscribe_without_losing_the_changed_hint`, `cmd_config_runtime.rs`
    `threads_change_reaches_the_running_engine_without_pause`, `cmd_mcp_service.rs`
    `server_lifecycle_token_rotation_and_autostart` und `occupied_autostart_port_emits_notice_and_stays_off`.
  - Je Datei liegen die Budget-Tests in einem Modul `mod zeitbudget { use super::*; … }`. In `src/` steht es innerhalb des
    vorhandenen Testmoduls, in `cli_load.rs` innerhalb von `mod signals`.
  - Namen, `// spec:`-Tags, Attribute und Testkörper sind unverändert. Kein Test wurde entfernt, keine Grenze geändert und kein
    `#[ignore]` neu gesetzt.
  - **Maschinelle Prüfung** gegen `eeac3e03`: Alle 80 Funktionen sind ohne Leerraum zeichengleich, mit einer Ausnahme. In
    `http_fetch.rs` `response_timeout_aborts_after_the_configured_time` hat rustfmt wegen der tieferen Einrückung einen Match-Arm in
    `{ … }` gesetzt; das ändert die Bedeutung nicht. Der übrige Inhalt aller 48 Dateien ist ohne Leerraum unverändert, abgesehen
    vom Modulrahmen.

| Crate | verschoben | davon E-3 |
|---|---|---|
| os-app | 32 | 5 |
| openspider-desktop | 16 | – |
| os-fetch | 6 | – |
| os-analyze | 5 | 1 |
| os-store | 5 | – |
| os-engine | 4 | – |
| os-cli | 4 | – |
| os-export | 3 | – |
| os-loadtest | 2 | – |
| os-parse, os-testsite, os-integrations | je 1 | – |
| **Summe** | **80** | **6** |

- **`scripts/ci/zeitbudget.sh` (neu):**
  - Das Skript nimmt dieselbe Paketauswahl wie der Hauptlauf (`--workspace [--exclude …]` bzw. `-p …`). Damit bleibt die
    Feature-Auflösung gleich, und cargo baut nichts neu.
  - Es wählt nur die Testziele mit `mod zeitbudget` aus (`--test <datei>`, `--lib`) und ruft
    `cargo test --locked --no-fail-fast … -- zeitbudget:: --test-threads=1` auf.
  - Mit `--list` gibt es nur die Argumente aus. Auf dem Mini ist das für alle sechs Auswahlformen der CI geprüft; eine Auswahl ohne
    Budget-Tests endet mit 0.
- **CI:**
  - **`ci.yml`:**
    - Alle Hauptläufe laufen mit `-- --skip zeitbudget::`.
    - Neuer Schritt „Rust Zeitbudgets“ im Job `ci` (Windows mit den Ausnahmen wie im Hauptlauf; macOS Teil 1 `-p os-app`
      **vor** „Testprogramme von Teil 1 löschen“).
    - Neuer Schritt „Rust Zeitbudgets, Teil 2 (macOS)“ direkt nach Teil 2.
    - Neuer Schritt in `ci-tests-b` (`-p os-analyze -p os-app -p os-export -p os-ai`).
    - Job `spec-coverage`: Jeder Teil führt Hauptlauf und Spur vor `drop_test_binaries` aus, beide Ausgaben gehen nach `out.txt`.
    - Die bestehenden Schrittlimits (20/45/50 min, Job 150/120 min) sind unverändert.
  - **`spec-coverage-m2.yml`:** Hauptlauf plus Spur, beide nach `rust-tests.txt`.
  - **`spec-coverage.yml`:** Dort laufen keine Rust-Tests; es lädt die Belege aus `spec-coverage-m2`. Unverändert.
  - **`scripts/ci/linux-core.sh`:** Schritt `test` mit Hauptlauf und Spur (Skip-Liste in beiden). Schritt `golden`
    (`linux_server` gegen die Release-Binärdatei) führt seinen Budget-Test jetzt ebenfalls einzeln aus.
  - **`release-macos.yml`** (Schritt `test`, über den Entwurf hinaus): Dort lief `cargo test --workspace` mit allen Budgets
    parallel. Jetzt Hauptlauf plus Spur; das Limit ist unverändert.
  - **Weitere Stellen:** `perf-diag.yml:172` ruft `a_closed_loopback_port_is_connection_refused` per Teilzeichenfolge auf und trifft
    den Test weiter. `scripts/gate/workspace_tests.sh` (M1-N26, Altbestand) und die Benchmark-Skripte sind unverändert.
- **Limit des Spur-Schritts: 10 min.** Gemessen auf dem Mini (M1): die ganze Spur 142 s, davon os-app 68 s und der Rest 75 s. Das
  längste Einzelziel ist `beta_n04` mit 19 s. 10 min sind gut das Vierfache der ganzen Spur und sollen langsamere GitHub-Runner
  (vor allem Windows) abdecken, ohne einen Hänger lange laufen zu lassen. Nach den ersten CI-Läufen kann das Limit an den dort
  gemessenen Zeiten nachgeschärft werden.
- **Doku:** `CLAUDE.md` hat eine neue Regel „Zeitbudgets“ (nur Rust; Paket A ergänzt Playwright und Vitest). In
  `docs/plan/M1.md` ist Regel 8 ergänzt: Wanduhr-Budgets sind auch im Modul `zeitbudget` zulässig.
- **Mac mini:** `docs/plan/M4-reports/fix-budget-lane-gate.patch` ist ein Diff gegen das heute gelesene `gate.sh`. `WS` läuft mit
  `--skip zeitbudget::`, neu ist `WSBUDGET scripts/ci/zeitbudget.sh --workspace`. Das Skript auf dem Mini selbst ist nicht geändert.

### B.2 Nachweise (Mac mini, Baum `wt/ai-d03`)

**(1) Jede Testfunktion existiert genau einmal, entweder im Hauptlauf oder in der Spur.** Grundlage ist `cargo test --workspace
--locked -- --list` vorher (`eeac3e03`) und nachher, jeweils ohne Filter, mit `--skip zeitbudget::` und mit `zeitbudget::`.
Verglichen wurde je Testprogramm und Testpfad; bei den Pfaden nachher ist das Segment `zeitbudget::` entfernt.

| Liste | Einträge |
|---|---|
| vorher, ohne Filter | 6 735 |
| nachher, ohne Filter | 6 735 (Namen identisch, ohne Duplikate) |
| nachher, Hauptlauf (`--skip zeitbudget::`) | 6 655 |
| nachher, Spur (`zeitbudget::`) | 80 |
| Hauptlauf + Spur | 6 735, Schnittmenge 0 |

**(2) Die Spec-Abdeckung ist unverändert.** `os-parity coverage` lief wie im CI-Job `spec-coverage`, also M1 mit Paritätsbericht,
Evidenz und `--strict`. Dazu kam `--milestone M4` nur mit der Rust-Ausgabe. Eingabe war vorher der volle Lauf, nachher Hauptlauf und
Spur aneinandergehängt.

| | vorher | nachher |
|---|---|---|
| M1 (Exit 0) | 242 IDs: implemented 239, verified 3, open 0; Zusatz 7 implemented | identisch |
| M4, nur Rust (Exit 1 wegen fehlender Frontend-Belege, wie vorher) | 128 IDs: implemented 49, deferred 2, open 77; Zusatz 25/2 | identisch |
| Status je ID (`*-status.json`) | M1 249, M4 155 IDs | alle gleich |
| Test-Zuordnungen je ID | M1 2 777, M4 3 128 | gleich bis auf das Pfadsegment `zeitbudget::` |
| `ignored_without_valid_reason` | – | gleich |

**(3) Laufzeit der Spur je Crate** (Mini M1, seriell, aus Zeitstempeln je Testprogramm):

| Crate | Tests | Sekunden |
|---|---|---|
| os-app | 32 | 67,5 |
| os-cli | 4 | 19,5 (davon `cli_basics` 17,9: der Test startet die Binärdatei mehrfach) |
| openspider-desktop | 16 | 19,0 |
| os-export | 3 | 4,6 |
| os-engine | 4 | 4,5 |
| os-fetch | 6 | 3,3 |
| os-analyze | 5 | 3,0 |
| os-store | 5 | 1,6 |
| os-integrations | 1 | 0,8 |
| os-loadtest | 2 | 0,4 |
| os-parse | 1 | 0,2 |
| os-testsite | 1 | 0,2 |
| Testprogramme ohne Treffer (`--lib`-Ziele anderer Crates) | – | 0,8 |
| **Spur gesamt** | **80** | **142** |

Vorher dauerte der volle Lauf 2 036 s. Nachher dauert der Hauptlauf 2 041 s, dazu kommt die Spur mit 143 s. Netto kostet die Spur
auf dem Mini also rund 2,5 min.

### B.3 Gate (Mini, unter `heavy.lock`, neue Form)

| Schritt | Ergebnis |
|---|---|
| `cargo fmt --all --check` | 0 |
| `cargo deny check` | 0 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 |
| vorher: `cargo test --workspace --locked --no-fail-fast` | 6 650 passed, 0 failed, 86 ignored |
| Hauptlauf: `cargo test --workspace --locked --no-fail-fast -- --skip zeitbudget::` | 6 570 passed, 0 failed, 86 ignored |
| Spur: `scripts/ci/zeitbudget.sh --workspace` | 80 passed, 0 failed |
| Summe nachher | 6 650 passed, 0 failed, 86 ignored, also gleich vorher |

`main` war zum Zeitpunkt des Gates unverändert `eeac3e03` (`git fetch`); es war nichts einzumergen.

### B.4 „Folgt nach Merge“

Keiner der 80 Tests liegt in den gesperrten Dateien. Geprüft habe ich außerdem die Köpfe der Zweige `fix/lifecycle-crash-test`,
`int/fix-segment-busy-2`, `int/s02-s02b` und `fix/win-start-diag` auf neue Wanduhr-Vergleiche. Gefunden habe ich nur Wartepunkte
(z. B. `lifecycle_crash.rs` `KILL_WINDOW` als Schleifenbedingung, `acceptance_s02*_support` mit 120 s), Hängeschutz (20/30 s) und
Messproben mit `#[ignore]`, aber kein neues Budget. **Es folgt nichts nach.** Nach jedem dieser Merges ist die Prüfung aus B.5 zu
wiederholen.

### B.5 Rust-Wächter, Probelauf (E-7, nicht blockierend, nicht eingecheckt)

Die Heuristik prüft Testfunktionen außerhalb von `zeitbudget`, ohne `#[ignore = "Benchmark…"]` und ohne `start_paused`, deren
`assert!` einen aus `elapsed()`/`Instant` abgeleiteten Wert mit `<`/`<=` vergleicht.

- Nach dem Umbau gibt es 25 Treffer in 21 Tests; drei davon erkennt die Heuristik als Schleife.
- Alle Treffer sind Wartepunkte bzw. Hängeschutz aus 2.3 und gehören nicht in die Spur, z. B. `acceptance_d05_app.rs` 120 s,
  `cmd_view_basic.rs` 10 s, `render_integration.rs` 25 s, `acceptance_k10_limits.rs` 1 s/5 s.
- Budgets, die in Hilfsfunktionen liegen (`runtime_common::eventually`), sieht die Heuristik nicht.
- Für einen blockierenden Wächter wären also etwa 21 Ausnahmen nötig.
- Empfehlung: in Paket A oder später als nicht blockierenden Bericht in `spec-coverage` einhängen, wenn gewünscht. Bis dahin prüft
  das Fable-Review die Regel aus `CLAUDE.md`.

### B.6 Tests, deren Grenze von der Spec abweicht (unverändert; zur Klärung an den Planer)

| Datei:Zeile (nach dem Umbau) | Test | Testgrenze | Spec-Grenze | Spec-Fundstelle | Richtung |
|---|---|---|---|---|---|
| `crates/os-app/tests/pause_merge.rs:188` (und `:214`) | `reveal_waits_for_the_merge_only_within_its_budget` | ≤ 3 s (danach < 1 s) | höchstens 2 s | `docs/spec/01-crawl.md:1828` „wartet höchstens 2 s auf die Rückführung“ | laxer |
| `crates/os-analyze/tests/fix_wal_checkpoint.rs:72` | `final_checkpoint_waits_at_most_briefly_for_a_held_reader` | < 2 s | höchstens 100 ms | `docs/spec/01-crawl.md:2022` „wartet höchstens 100 ms auf laufende Lesezugriffe“ | laxer |
| `crates/os-store/tests/pause_merge.rs:45` | `a_reader_holding_a_snapshot_delays_the_final_checkpoint_only_briefly` | ≤ 300 ms | höchstens 100 ms | `docs/spec/01-crawl.md:1817` „wartet höchstens 100 ms auf laufende Lesezugriffe“ | laxer |
| `crates/os-fetch/tests/http_fetch.rs:650` | `throttling_wait_is_not_part_of_the_response_time` | < 400 ms | nicht über 0,100 s | `docs/spec/01-crawl.md:531` | laxer |
| `crates/os-integrations/tests/ga4_api.rs:978` | `selection_changes_are_debounced_into_one_check` | 450–800 ms | höchstens 500 ms | `docs/spec/04-custom-integrations.md:1241` | laxer |
| `apps/desktop/e2e/settings/bridge-protocol.spec.ts:42` (Paket A, Playwright) | „Theme-Wechsel im Kern erreicht ein geöffnetes Fenster ohne Neuladen (settingsChanged)“ | 1000 ms | ≤ 200 ms | `docs/spec/05-ui.md:1740` | laxer |
| `crates/os-engine/tests/perf_backpressure.rs:127` | `a_slow_store_throttles_the_crawl_but_it_continues_loses_nothing_and_ends` | Stillstand < 5 s | nie mehr als 30 s | `docs/spec/07-performance.md:28` | strenger |

UI-Ergänzung aus Paket A (ebenfalls unverändert):

| Datei:Zeile | Test | Testgrenze | Spec-Grenze | Spec-Fundstelle | Richtung |
|---|---|---|---|---|---|
| `apps/desktop/e2e/settings/bridge-protocol.spec.ts:43` | „Theme-Wechsel im Kern erreicht ein geöffnetes Fenster ohne Neuladen (settingsChanged)“ | 1000 ms | ≤ 200 ms | `docs/spec/05-ui.md:1740` | laxer (steht schon oben) |
| `apps/desktop/e2e/alpha/acceptance-overview-end.spec.ts:26` (`PROMPT_MS`) | drei Tests „… without delay“ | < 1500 ms | „wird nicht gewartet“, sonst „längstens 3 s nach dem Endsignal“ | `docs/spec/05-ui.md:485` | Auslegung: strenger als 3 s, die Spec nennt für „ohne Warten“ keine Zahl |

Nicht als Abweichung gezählt sind Grenzen, für die die Spec ausdrücklich eigene Schwellen der E2E-Läufe vorsieht
(`docs/spec/07-performance.md:5`: Budgets von UI-143/UI-145 gelten im Release-Build auf der Referenzhardware). Dazu gehören
`n04-live` (1000 ms) und `livedetail-detail` (3 s × Rechnerfaktor); beide sind als Testannahme gekennzeichnet.

Folgepunkt (E-5, nur vermerkt): `crates/os-engine/tests/lifecycle_hook.rs`
`the_hook_runs_within_a_second_of_the_regular_end_after_the_checkpoint_and_before_wait_returns` sollte auf simulierte Zeit umgestellt
werden (Regel 8, `docs/plan/M1.md:49`).

### B.7 Commits (Zweig `fix/budget-lane`, nicht gepusht)

`b8cb0182` (ci), `9b02ca6b` … `c40fcc2d` (test, je Crate ein Commit, 12 Commits), `35b65687` (docs: Regel und Gate-Patch), dazu der
Commit mit diesem Bericht.

---

## Phase 2, Paket A (UI) – umgesetzt am 30.11.2026

Basis ist `int/diag-budget` mit Paket B, dem Windows-Diagnosepaket, `main` `2488ca8e` und dem YAML-Fix `5e4573dc`. Die
Diagnose in `b4-enter`, `e2e/support/bridge.ts` und `e2e/fixtures/app.ts` ist nicht angefasst; `b4-enter` ist ein Wartepunkt und
bleibt in der Suite.

### A.1 Umbau

**Playwright: 19 Tests in die Spur.** Dazu kommt ein neuer, abgetrennter Test aus `n04-live`. Mit den 2 Tests von UI-146 umfasst die
Spur je Engine 22 Tests.

| Datei | Tests mit `@zeitbudget` | Herkunft der Grenze |
|---|---|---|
| `beta/n04-live.spec.ts` | neuer Test „5000 fixture URLs: the detail tabs show live rows within one second each“; der Haupttest bleibt in der Suite (Tab-Inhalt mit 10 s statt 1000 ms) | Testannahme |
| `beta/control.spec.ts` | 1 | Testannahme |
| `beta/overview.spec.ts` | 1 (E-4) | Testannahme (Standardfrist 5 s) |
| `beta/preferences.spec.ts` | 1 | Theme wörtlich, Sprache Testannahme |
| `beta/detail-during-crawl.spec.ts` | 1 | Testannahme |
| `beta/shift-range-live.spec.ts` | 1 | Testannahme |
| `mcp/bridge.spec.ts` | 2 (Autostart; Status mit 10-min-Ablauf, E-6) | wörtlich OUT-285 |
| `viz/viz.spec.ts` | 1 | wörtlich UI-090 |
| `settings/settings.spec.ts` | 1 | wörtlich UI-120 |
| `settings/bridge-protocol.spec.ts` | 1 | Testannahme (laxer als Spec, B.6) |
| `sidebar-chart/sidebar-chart.spec.ts`, `sidebar-chart/perf.spec.ts` | je 1 | wörtlich UI-102 |
| `alpha/acceptance-overview-end.spec.ts` | 3 | Testannahme |
| `acceptance/livedetail-detail.spec.ts` | 3 (Lag-Test, Auswahlwechsel, Pfeiltaste) | Testannahme |
| `acceptance/livedetail-live.spec.ts` | 1 (Lag-Test) | wörtlich UI-018 |
| `viz/perf.spec.ts` | 2 (UI-146, Tag je Test) | wörtlich ×`SLACK` |

- **Kennzeichnung:** Jede Grenze ohne Spec-Zahl hat eine Zeile `// Testannahme: …` an der Grenze bzw. am Test. Keine Grenze ist
  geändert, kein Test entfernt.
- **Konfiguration** (`playwright.config.ts`):
  - Das Hauptprojekt hat `grepInvert: /@zeitbudget/`.
  - `<engine>-perf` hat `grep: /@zeitbudget/`, `workers: 1` und `dependencies: [engine]` wie bisher.
  - `PERF`, `LAG`, `LAG_FILES`, `OS_E2E_LAG` und `<engine>-lag` entfallen.
  - Neuer `globalSetup` `e2e/support/warmup.ts`: Er lädt `/`, `/settings.html` und `/viz.html` einmal vor (auf dem Mini 2,6–4,0 s)
    und misst nichts.
- **Der Tag steht immer am Test, nie an `test.describe(…)`.** `os-parity coverage` (`coverage/frontend.rs`) erkennt
  `test.describe(titel, { tag }, …)` nicht als Gruppe. Im Abdeckungsvergleich verloren die beiden UI-146-Tests dadurch ihre Zuordnung
  (`no_result`); korrigiert in `32a104b4`. Der Wächter verbietet Gruppen-Tags jetzt. Offener Punkt: Der Parser selbst ist nicht
  angepasst (os-parity, außerhalb des Pakets).

**Vitest: 3 Tests in die Spur.**
- `render.zeitbudget.test.ts` (SVG < 5 s), `force.zeitbudget.test.ts` (2 000 Knoten < 10 s) und `force3d.zeitbudget.test.ts`
  (< 2 s je Schritt, Testannahme) liegen neben den Originalen. Die Tests sind unverändert, die Hilfsfunktionen kopiert.
- `vitest.config.ts` schließt `*.zeitbudget.test.*` aus. `vitest.zeitbudget.config.ts` hat `fileParallelism: false` und
  `maxWorkers: 1`; sie ist nicht per `mergeConfig` von der Hauptkonfiguration abgeleitet, weil dabei die `include`-Listen
  aneinandergehängt würden.
- Skript `npm run -w apps/desktop test:zeitbudget`.

**Wächter `src/ui/static/zeitbudget.test.ts`** (in `check:static`, 5 Tests):
- **Was er meldet:** `toBeLessThan…` auf Zeitwerten (`…Ms`, `ms`, `latency`, `elapsed`, `duration`, `median`, `Date.now()`,
  `performance.now()`, `xAt - y`) und `{ timeout: n }` mit n ≤ 3000 außerhalb eines Tests mit `@zeitbudget`. Für Vitest meldet er
  Zeitvergleiche gegen die Wanduhr in Dateien ohne Fake-Timer.
- **Selbsttest:** Er findet die Formen der Bestandsaufnahme und lässt getaggte Tests durch.
- **Ausnahmen** (jede mit Grund):
  - übersprungene Dateien: `e2e/perf/**` und `e2e/grid/**` (eigene Konfigurationen), die Nightly-Messung und `*.zeitbudget.test.*`;
  - Einzelstellen: die Hilfsfunktion `status` in `mcp/bridge.spec.ts` (nur aus getaggten Tests aufgerufen) und zwei 1-s-Fristen
    innerhalb von `toPass()` (Wartepunkte).
- **Grenze des Ansatzes:** Indirekte Formen (Frist in einer Hilfsfunktion einer anderen Datei) erkennt er nur über die Hilfsfunktion
  selbst.

**CI:**
- **`ui-e2e.yml`:**
  - Die vier `*-lag`-Jobs heißen jetzt `*-zeitbudget` (macOS-WebKit, Windows-Chromium, Linux-Chromium, Linux-WebKit).
  - Ihr Schritt „E2E-A Zeitbudgets“ läuft mit `if: ${{ !cancelled() && matrix.budget }}` und
    `--project=<engine>-perf --no-deps --workers=1`. Er entfällt also nach einem roten früheren Schritt nicht mehr stillschweigend.
  - Linux-WebKit läuft mit `OS_VIZ_FPS_ADVISORY=1` (E-8). Windows behält `OS_DIAG_SLOW_MS`.
  - `perf: true` und der Perf-Schritt in den Shards sind entfernt.
  - Limits: Schritt 45 min, Job 60 min. Gemessen auf dem Mini: knapp 14 min Testzeit je Engine.
- **`spec-coverage-m2.yml`:**
  - Ebenfalls vier Zeitbudget-Jobs mit `playwright-m2-perf.xml`, statt des Perf-Schritts nach Shard 1. Dort hätte die längere Spur
    das Joblimit von 60 min gesprengt.
  - `OS_DIAG_SLOW_MS: 500` für die Windows-Jobs.
  - Schritt „vitest-JUnit Zeitbudgets“ (`vitest-zeitbudget-m2.xml`, wird hochgeladen und an `--frontend-junit` übergeben).
- **Belegzählung** in `spec-coverage-m2.yml` und `spec-coverage.yml`:
  - vorher 7/3 bzw. 5/1, jetzt 9/4;
  - Begründung: Die Matrix hat 9 Shard-Jobs mit `playwright-m2.xml` (macOS 3, Windows 2, Linux-Chromium 2, Linux-WebKit 2) und
    4 Zeitbudget-Jobs mit `playwright-m2-perf.xml`;
  - schon vor diesem Paket waren es 9 Shards mit 4 Perf-Schritten, die alten Zahlen waren also veraltet;
  - `spec-coverage.yml` lädt dieselben Artefakte und übergibt jetzt auch `vitest-zeitbudget-m2.xml`.
- **`ci.yml`:** Schritt „vitest Zeitbudgets“ nach „vitest“ (10 min; auf dem Mini 3 s).
- **`release-macos.yml`:** `test:zeitbudget` im Schritt `app`.
- **Nicht angefasst:** `ui-nightly.yml` und `spike-grid.yml`.

**Doku:**
- `CLAUDE.md`: Regel um Playwright und Vitest ergänzt; die Pflichtbefehle enthalten jetzt `test:zeitbudget`.
- `docs/plan/M4.md` 7.1:
  - `n04-live`, `control`, `overview` und `lifecycle_hook` stehen als „durch die Spur erledigt“ (die Zeilen entfallen nach grünem
    CI-Lauf);
  - `polish/layout` steht als nicht erledigt (keine Zeitprüfung).
- Gate-Patch: zusätzlich `step VTBUDGET npm run -w apps/desktop test:zeitbudget`.

### A.2 Workflow-YAML (Befund des Orchestrators zu Paket B)

- **Ursache:** Paket B hatte `ci.yml` ungültig gemacht. Zwei einzeilige `run:`-Werte endeten auf `zeitbudget::`; der Fix `5e4573dc`
  ist eingemergt.
- **Prüfung aller Workflows:** Nach allen Änderungen von A und B mit `ruby -ryaml -e 'YAML.load_file(ARGV[0])'` (Haupt-Mac,
  System-Ruby) – alle 31 Dateien unter `.github/workflows/` parsen. Das Muster „einzeiliges `run:` endet auf `:`“ kommt nicht mehr vor,
  auch nicht in `spec-coverage-m2.yml`, `release-macos.yml` oder `ui-e2e.yml`.
- **Dauerhafter Wächter `tests/release/workflows.test.mjs`:**
  - Teil 1, Zeilenmuster (immer): Ein einzeiliger `run:`-Wert ohne Anführungszeichen darf weder auf `:` enden noch `: ` enthalten.
    Dazu gibt es einen Selbsttest.
  - Teil 2, vollständiges Parsen über Ruby/Psych, ohne neue npm-Abhängigkeit. Ein npm-Parser für YAML ist nicht installiert
    (`yaml` steht nur als optionale Peer-Abhängigkeit von Vite im Lockfile). Ruby ist auf macOS und laut Runner-Image auf
    `ubuntu-latest` vorinstalliert; fehlt es, wird Teil 2 mit Hinweis übersprungen.
  - **Ungeprüft:** ob `ruby` auf dem Ubuntu-Runner tatsächlich bereitsteht. Das zeigt der erste CI-Lauf; im Protokoll steht dann
    entweder „ok“ oder „skip“.
- **Wo der Wächter läuft:**
  - `release-scripts.yml`: dort neu im `node --test`-Aufruf. Der Pfadfilter enthält jetzt `.github/workflows/*.yml`, damit jede
    Workflow-Änderung den leichten Lauf startet.
  - `release.yml`.
  - `spec-coverage.yml`, das alle `tests/release/*.test.mjs` ausführt.

### A.3 Nachweise (Mac mini, `wt/ai-d03`)

**(1) Jeder Playwright-Test läuft genau einmal je Engine, in der Suite oder in der Spur.** Grundlage ist `npx playwright test --list
--no-deps --project=<p>` vorher (`b06105fa`, ohne und mit `OS_E2E_LAG=split`) und nachher. Verglichen wurde nach Datei und Titel.

| | Chromium | WebKit |
|---|---|---|
| vorher: Haupt + perf | 811 + 2 = 813 | 811 + 2 = 813 |
| vorher mit `OS_E2E_LAG=split`: Haupt + lag + perf | 809 + 2 + 2 = 813 (gleiche Menge) | 809 + 2 + 2 = 813 (gleiche Menge) |
| nachher: Haupt + perf | 792 + 22 = 814 | 792 + 22 = 814 |
| Schnittmenge Haupt/Spur, Duplikate | 0, 0 | 0, 0 |
| nur vorher | – | – |
| nur nachher | der abgetrennte n04-Budget-Test | dto. |

Bei `n04-live` stehen beide Teile in der Liste: der Haupttest in `webkit`/`chromium`, der Budget-Test in `*-perf`. Gegenprobe:
`viz/perf.spec.ts` im Hauptprojekt meldet „No tests found“.

Vitest:
- vorher 1 487 bestanden und 2 übersprungen in 189 Dateien;
- nachher Suite 1 488 bestanden und 2 übersprungen in 190 Dateien (−3 verschobene Tests, +4 Wächtertests, +1 Datei);
- dazu die Spur mit 3 Tests in 3 Dateien.

**(2) Die Spec-Abdeckung M2–M5 ist unverändert.** `os-parity coverage --milestone M2|M3|M4|M5` lief einmal auf dem Quellstand vorher
und einmal auf dem Stand nachher, jeweils mit denselben Eingaben:
- dieselbe Rust-Ausgabe (aus Paket B);
- dieselbe Playwright-JUnit (WebKit, Suite und Spur nachher), denn Titel und Dateien sind unverändert;
- Vitest-JUnit vorher bzw. nachher (Suite und Spur).

| | IDs | Status je ID | Testzuordnungen vorher → nachher |
|---|---|---|---|
| M2 | 665 (590 + 75 Zusatz): 589 implemented, 1 open | gleich | 6 792 → 6 797: +5 durch den neuen n04-Budget-Test (UI-018/030/032/033/145); drei Vitest-Tests unter neuem Dateinamen (`*.zeitbudget.test.ts`) |
| M3 | 46 | gleich | 1 116 → 1 116; nur die drei Vitest-Dateinamen |
| M4 | 155 | gleich | 3 312 → 3 312 |
| M5 | 77 | gleich | 624 → 624 |

Die „open“-Werte stammen aus fehlenden Belegen dieses Teilvergleichs (nur WebKit, Rust-Stand von Paket B) und sind vorher wie nachher
gleich.

**(3) Laufzeit der Spur je Engine** (Mini, ein Worker, `CI=true`, also mit Retries 1; es gab keine Wiederholung):

| | WebKit | Chromium |
|---|---|---|
| Spur gesamt | 13,9 min (21 bestanden, 1 übersprungen: `sidebar-chart/perf` ohne `OS_V01_LARGE`) | 13,9 min (21 + 1) |
| MCP-Status mit 10-min-Ablauf | 601 s | 602 s |
| Lag Inlinks / Lag Tabelle | 84 s / 75 s | 85 s / 75 s |
| alle übrigen 17 Tests zusammen | etwa 65 s (je 0,8–9,6 s) | etwa 67 s |
| Vitest-Spur | 3 s (3 Tests) | – |

### A.4 Läufe vor Abgabe (Mini, unter `heavy.lock`)

| Lauf | Ergebnis |
|---|---|
| `npm run -w apps/desktop typecheck` | 0 |
| `npm run -w apps/desktop check:static` (mit Wächter) | 0, 35 Tests |
| `npm run -w apps/desktop test` | 0: 1 488 bestanden, 2 übersprungen (190 Dateien) |
| `npm run -w apps/desktop test:zeitbudget` | 0: 3 bestanden |
| Playwright WebKit Suite (`--project=webkit --workers=1`) | 0: 775 bestanden, 17 übersprungen (38,0 min) |
| Playwright WebKit Spur (`webkit-perf --no-deps --workers=1`) | 0: 21 bestanden, 1 übersprungen (13,9 min); nach der Tag-Korrektur an UI-146 wiederholt, gleiches Ergebnis |
| Playwright Chromium Spur | 0: 21 bestanden, 1 übersprungen (13,9 min); lief vor der Tag-Korrektur an UI-146, die Testmenge ist laut Liste gleich |
| Playwright Chromium, alle 16 geänderten Specs im Hauptprojekt | 0: 49 bestanden (4,1 min) |
| `node --test tests/release/workflows.test.mjs` | 3/3 (Ruby-Parsen lief) |
| `node --test tests/release/orchestration.test.mjs` | 34/35. Rot ist nur Nr. 19 (macOS-Kopien in SHA256SUMS), weil `sha256sum` auf dem Mini die BSD-Variante ist; ebenso rot auf dem Ausgangsstand `b06105fa`, also nicht durch dieses Paket |

**Nur die CI kann zeigen (ungeprüft):**
- Windows-Chromium und Linux (Chromium, WebKit) in Suite und Spur;
- die neuen Matrix-Jobs `*-zeitbudget` in `ui-e2e.yml` und `spec-coverage-m2.yml`;
- die Belegzählung 9/4 im Gate-Modus;
- Ruby auf `ubuntu-latest` für den YAML-Wächter;
- die Laufzeit der Spur auf GitHub-Runnern;
- macOS Intel.

### A.5 Offene Punkte

- **Parser `os-parity coverage/frontend.rs`:** Er unterstützt `test.describe(titel, { … }, fn)` nicht. Heute verhindert das der
  Wächter; eine Korrektur des Parsers wäre ein eigenes kleines Paket.
- **CI-Limits:** Die Limits der Budget-Jobs (Schritt 45 min) und des Vitest-Schritts (10 min) nach den ersten CI-Läufen an den dort
  gemessenen Zeiten nachschärfen.
- **`checkliste-release.md:6`:** Der Befehl (`--project=chromium-perf --project=webkit-perf --no-deps`) gilt weiter. Die Spur umfasst
  jetzt aber 22 Tests je Engine statt 2; der Strikt-Lauf auf dem Mini dauert deshalb etwa 28 min statt wenige Minuten.
- **Folgepunkt E-5** (unverändert): `lifecycle_hook` auf simulierte Zeit umstellen.

# fix-win-start-diag – Diagnose für den roten Windows-Start in b4-enter

Zweig `fix/win-start-diag`, Worktree `openspider-wt/fix-win-start-diag`, Basis `main` `eeac3e03`. Gebaut und getestet nur
auf dem Mac mini (Baum `wt/fix-ai-preview-stale`, unter `heavy.lock`). Reines Diagnosepaket: **ohne `OS_DIAG_SLOW_MS` ändert
sich kein Verhalten.**

## Spec-Bezug

Diagnose ist kein Spec-Verhalten. `docs/spec/06-output-ops.md` wurde durchsucht: OUT-230 ist „Crawl-Datei speichern und
öffnen“, OUT-240…244 beschreiben Logdateien, Log-Level und das Diagnosepaket für Nutzer – keiner deckt stderr-Messzeilen für
CI ab. Die Tests tragen deshalb `// Diagnose (fix-win-start-diag), kein Spec-Verhalten`; die Regel „jede Funktion
referenziert eine Spec-ID“ greift hier nicht.

## Gemeinsame Schwelle

`os_store::open::slow_threshold()` liest `OS_DIAG_SLOW_MS` **einmal je Prozess** (`OnceLock`). Eine ganze Zahl (z. B. `500`)
schaltet ein; ungesetzt, leer oder keine ganze Zahl → `None` = aus. Ohne Schwelle wird an keiner Stelle `Instant::now()`
gerufen, es entsteht keine Zeile. Gemeldet wird, wenn ein Messwert die Schwelle **überschreitet** (`>`). Die Tests setzen
die Variable nie prozessweit, sondern injizieren Schwelle und Ziel.

## 1. Schreib-Thread (`crates/os-app/src/write_queue.rs`)

`submit`, `submit_file`, `submit_admin` sind jetzt `#[track_caller] fn … -> impl Future<Output = …> + Send + 'a`, die die
Aufrufstelle merken und eine private `…_at`-Funktion erwarten. Für Aufrufer bleibt alles gleich (Argumente, Rückgabewert
nach `.await`, `Send`); eingereiht wird wie bisher erst beim ersten `poll`. (`#[track_caller]` auf `async fn` ist auf 1.99.1
nicht wirksam, daher die ausgeschriebene Form.)

```rust
#[track_caller]
pub fn submit_admin<'a, T: Send + 'static>(&'a self, f: impl FnOnce() -> Result<T, CmdError> + Send + 'static)
    -> impl Future<Output = Result<T, CmdError>> + Send + 'a {
    let caller = Location::caller();
    async move { self.submit_admin_at(caller, f).await }
}
…
let queued = diag.queued();                       // None ohne Schwelle
if !self.send(Msg::Job(Box::new(move |_| {
    let result = diag.measure(caller, queued, || { catch_unwind(…) });
```

Zeile: `[wq] caller=<datei:zeile> wait_ms=<einreihen→beginn> run_ms=<laufzeit>`. `wait_ms` enthält die Zeit hinter
anderen Aufträgen der Hauptspur, `run_ms` das Öffnen der Verbindung im Auftrag. Hinweis: Alle `crawls.*`-Befehle laufen
über den Helfer `commands/crawls.rs:81`; deren Zeilen nennen deshalb diese Stelle, nicht den einzelnen Befehl.

## 2. Öffnen (`crates/os-store/src/open.rs`)

`open_sqlite` und `open_sqlite_immutable` laufen über `timed_open`; der eigentliche Öffnungscode ist unverändert in
`open_sqlite_plain` / `open_sqlite_immutable_plain` verschoben.

```rust
pub(crate) fn open_sqlite(path: impl AsRef<Path>, flags: OpenFlags) -> rusqlite::Result<Connection> {
    let path = path.as_ref();
    timed_open(path, slow_threshold(), emit_stderr, || open_sqlite_plain(path, flags))
}
```

Zeile: `[open] path=<nur Dateiname> ms=<dauer> busy=n/a`. **Busy-Wiederholungen werden nicht gezählt:** Den 5-s-Timeout
setzen die Aufrufer (`registry/management.rs`, `registry/index.rs` …) erst nach dem Öffnen per `busy_timeout`, und ein
eigener Busy-Handler würde ihn ersetzen – laut Auftrag nicht gemacht. Gemessen wird also nur das Öffnen selbst (dort
schlüge ein Virenscanner beim Anlegen/Öffnen der Datei zu); die Wartezeit auf Sperren steckt in `run_ms` der `[wq]`-Zeile
und in `start_crawl_ms`.

## 3. Crawl-Start (`crates/os-app/src/session/control.rs`)

In `start_with_fetcher`: Zeit von der Anforderung bis zum Erhalt von `service.mutation` und Dauer des
`spawn_blocking(os_engine::start_crawl)`. Gemeldet wird vor der Fehlerauswertung (auch ein gescheiterter Start erscheint):

```rust
let start_crawl_since = diag.now();
let started = tokio::task::spawn_blocking(move || runtime.block_on(os_engine::start_crawl(fetch, request, deps))).await;
diag.report(wait_mutation, start_crawl_since);
let h = started.map_err(|e| internal("start crawl", e.to_string()))?.map_err(engine_error)?;
```

Zeile: `[start] wait_mutation_ms=… start_crawl_ms=…`. Der API-Weg (`start_apis`) ist nicht gemessen.

## 4. Fehleranhang der Tests (`apps/desktop/e2e/…`)

- `support/bridge.ts`: `Bridge.home` und `bridgeHomeReport(home, 200)` – Liste `<home>/crawls/**` mit Größe und
  `wal=<größe|none> shm=<größe|none>` (Namen relativ zum Ordner) sowie die letzten 200 Zeilen jeder Datei unter
  `<home>/logs/**`. Wirft nie.
- `fixtures/app.ts`: `app.bridgeFiles()` (nur Diagnose; `null` ohne Bridge).
- `acceptance/b4-enter.spec.ts`: `diagnose()` hängt Crawl-Liste und Logs an den Anhang; die Fehlermeldung bekommt die
  Crawl-Liste (letzte 1000 Zeichen) und den Hinweis auf die Logs im Anhang. Die Start-Abfrage nach bestätigter Rückfrage im
  Test „Enter in the Replace question is the default action“ läuft jetzt über `expectStartPath` (gleiche Erwartung, gleiches
  Zeitlimit – `expect.poll` ohne Meldung wie zuvor). Grüner Pfad unverändert: `diagnose()` läuft nur im `catch`.

## 5. CI (`.github/workflows/ui-e2e.yml`)

- Schritt `E2E-A`: `OS_DIAG_SLOW_MS: ${{ runner.os == 'Windows' && '500' || '' }}` – nur Windows-Jobs (`windows-chromium-1/2`,
  `windows-chromium-lag`); auf macOS/Linux ist der Wert leer = aus. Der Perf-Schritt (Laufzeitbudgets) bleibt ohne Variable.
- Neuer Schritt vor den Tests, nur Windows, `continue-on-error: true`, `shell: pwsh`:
  `Get-MpComputerStatus | Select-Object RealTimeProtectionEnabled, AntivirusEnabled | Format-List`. Rein lesend, keine
  Ausnahme, keine Einstellung geändert.
- `spec-coverage.yml` startet kein Playwright (lädt nur JUnit-Artefakte) – nicht geändert. Weitere Workflows mit Windows-
  Playwright (`spec-coverage-m2.yml`, `ui-nightly.yml`, `spike-grid.yml`) waren nicht im Auftrag und sind unverändert.

## 6. Lasttest (`crates/os-loadtest/…`)

- `tests/engine_adapter.rs`: `metric()` meldet bei fehlendem Messwert zuerst `crawler_error`, falls vorhanden
  (`Crawler gescheitert (crawler_error): <text>`); `seeded_hard_kills_…` prüft das direkt nach dem Lauf. Keine Lockerung:
  Der Test ist genauso rot, nur mit dem Fehlertext. Neuer Test
  `a_failed_crawler_reports_its_error_text_instead_of_a_missing_metric`.
- `src/proc.rs`: `finish()` merkt die letzten 20 stdout-Zeilen des Kindes; „Kind endete mit Code …“ hängt sie an
  (`exit_message`). stderr des Kindes geht wie bisher direkt an den Elternprozess (nicht umgeleitet, keine
  Verhaltensänderung). Test `a_failed_child_message_carries_its_last_lines`. Die Zeilen sind Protokollzeilen des Kindes
  (`READY`/`PROGRESS`/`DIAG`); `READY` kann einen temporären Pfad enthalten – nur im Testprotokoll.

## 7. Tests

| Test | Prüft |
|---|---|
| `os-store open::slow_diag_tests::slow_open_reports_file_name_and_duration_only_above_threshold` | künstlich langsames Öffnen (40 ms, Schwelle 5 ms) → genau `[open] path=langsam.ospider ms=≥40 busy=n/a`, kein Verzeichnis in der Zeile; ohne Schwelle und mit 60 s nichts |
| `os-store open::slow_diag_tests::threshold_parses_whole_milliseconds_and_ignores_everything_else` | `"500"`, `" 1 "` → an; `None`, `""`, `"abc"`, `"-5"`, `"1.5"` → aus; `>`-Grenze |
| `os-app write_queue::slow_diag_tests::slow_jobs_report_caller_wait_and_run_above_threshold` | 60-ms-`submit_admin`, dahinter `submit` und `submit_file` → drei Zeilen, `caller` = diese Testdatei mit Zeile im Aufrufbereich, `run_ms≥60` bzw. `wait_ms≥40` |
| `os-app write_queue::slow_diag_tests::without_threshold_nothing_is_reported` | gleiche Aufträge ohne Schwelle und mit 60 s → keine Zeile |
| `os-app session::control::start_diag_tests::slow_start_reports_mutation_wait_and_start_duration` | 50 ms gehaltene Sperre + 40 ms „Start“ → `[start] wait_mutation_ms=≥40 start_crawl_ms=≥40`; ohne Schwelle / 60 s nichts |
| `os-loadtest` (2 Tests, s. o.) | Fehlertext statt „Messwert fehlt“; Kind-Exit mit letzten Zeilen |

Der Start-Test treibt die Messbausteine (`StartDiag::now/report`) mit echter `tokio::sync::Mutex` und `spawn_blocking`,
nicht den ganzen `start_with_fetcher` (der bräuchte eine injizierbare Schwelle in `SessionService`, eine weitere Datei).

## Nachweis „ohne Variable unverändert“

- Ohne Schwelle: `queued()`/`now()` liefern `None`, `measure`/`timed_open` rufen den Auftrag direkt, `report` kehrt sofort
  zurück – kein Zeitstempel, keine Ausgabe (Tests „without_threshold…“, „…None…“).
- Auftragsreihenfolge und Einreihen beim ersten `poll` unverändert; Panik-/Fehlerbehandlung im Auftrag unverändert (nur
  umschlossen). Öffnungscode wörtlich übernommen.
- Die vollständigen Bestandstests von `os-app` (1021), `os-store`, `os-loadtest` laufen ohne Variable grün; b4-enter grün.
- CI: auf macOS/Linux ist der Wert leer → aus.

## Beispielausgaben (Mac mini, `OS_DIAG_SLOW_MS=1`, provozierter Fehler)

Vorübergehend (nicht committet) erwartete der Test „Enter in the Replace question …“ `/fast/PROVOZIERT` statt `/fast/s2`.
Chromium, 1 Worker: 1 failed (wie gewollt); 29 `[wq]`-, 2 `[open]`-, 2 `[start]`-Zeilen in der Bridge-stderr.

Fehlermeldung (Auszug, Kurzform; volle Pfade im `crawlsList`-Feld stammen aus der bestehenden Diagnose, nicht aus diesem
Paket):

```
Diagnosis (also attached with bridge stderr): {"replaceDialogOpen":false,"session":{…,"phase":"completed","startUrl":"http://127.0.0.1:49379/fast/s2"},"crawlsList":{"ms":4,…}}
--- bridge crawls ---
.index.sqlite size=20480 wal=none shm=none
.registry.sqlite size=24576 wal=none shm=none
01a22c88-8e8f-7510-bf34-2a17cabd6333.ospider size=675840 wal=none shm=none
01a22c88-92f4-7aac-9018-7725c875ba5d.ospider size=499712 wal=605672 shm=32768
--- bridge stderr, last 1500 of 2289 chars ---
…
[wq] caller=crates/os-app/src/commands/crawls.rs:81 wait_ms=0 run_ms=5
[start] wait_mutation_ms=0 start_crawl_ms=44
[open] path=.index.sqlite ms=9 busy=n/a
[wq] caller=crates/os-app/src/commands/crawls.rs:81 wait_ms=0 run_ms=20
[open] path=01a22c88-92f4-7aac-9018-7725c875ba5d.ospider ms=2 busy=n/a
(bridge logs: see attachment)
```

Weitere `[wq]`-Stellen im selben Lauf: `session/control.rs:620`, `session/analysis.rs:218` (bis `run_ms=61`),
`commands/sidebar.rs:278` (bis `wait_ms=48`), `commands/sidebar_ext.rs:257`, `views/mod.rs:157`.

Anhang (zweiter Lauf mit JSON-Reporter, Logs-Teil):

```
--- bridge logs ---
=== logs/openspider.log (2266 bytes, last 200 lines) ===
2026-11-30T15:46:17.872+01:00 INFO os_engine::crawl: Crawl gestartet [crawl_id="01a22ceb-…" threads=5]
…
2026-11-30T15:46:17.930+01:00 INFO os_engine::crawl: Crawl beendet [crawl_id="01a22ceb-…" crawled=2 state="Completed"]
```

## Läufe (Mac mini, Rust 1.99.1)

| Lauf | Ergebnis |
|---|---|
| `cargo fmt --all --check` | grün (nach `cargo fmt --all`) |
| `cargo clippy -p os-store -p os-app -p os-loadtest --all-targets --locked -- -D warnings` | grün |
| `cargo test -p os-store --locked` | 349 bestanden, 0 fehlgeschlagen |
| `cargo test -p os-loadtest --locked` | 59 bestanden, 0 fehlgeschlagen |
| `cargo test -p os-app --locked --no-fail-fast` | 179 Testbinärdateien, 1021 bestanden, 0 fehlgeschlagen, 7 ignoriert (41 min) |
| `cargo build --locked -p os-app --features e2e-bridge --bin os-app-bridge` | grün |
| `npm run -w apps/desktop typecheck` | grün |
| `b4-enter.spec.ts`, Chromium + WebKit, `--workers=1` | 27 bestanden (2,0 min) |
| `b4-enter` provoziert, `OS_DIAG_SLOW_MS=1`, Chromium | 1 failed (gewollt), Zeilen und Anhang wie oben |

`npm run -w apps/desktop test` (vitest) nicht gelaufen: keine Datei unter `src/` geändert.

## Commits

| Commit | Inhalt |
|---|---|
| `94aa5b3b` | `store:` Schwelle, `[open]`-Messung, Tests |
| `0f5da8a6` | `app:` `[wq]` mit Aufrufstelle, `[start]`, Tests |
| `0a5e30a4` | `test:` Lasttest `crawler_error`, Kind-Exit mit letzten Zeilen |
| `d8a570e4` | `test:` b4-enter-Diagnose (Crawl-Ordner, Logs), zweite Start-Abfrage |
| `eb97086e` | `ci:` Windows `OS_DIAG_SLOW_MS=500`, Echtzeitschutz lesend |
| (dieser) | `docs:` Bericht |

## Ungeprüft / offen

- Windows selbst: Ob die Zeilen die Haltestelle festnageln, zeigt erst der nächste rote `windows-chromium-*`-Lauf. Der
  `Get-MpComputerStatus`-Schritt ist auf einem GitHub-Runner nicht ausprobiert (`continue-on-error`).
- Busy-Wiederholungen je Pfad werden nicht gezählt (s. Punkt 2); nur die Öffnungsdauer.
- `[wq]` für `crawls.*` nennt nur `crawls.rs:81`; unterscheiden ließe sich der Befehl erst mit `#[track_caller]` auf dem
  Helfer (eine weitere Datei).
- Der API-Startweg `start_apis` ist nicht gemessen.
- `OS_DIAG_SLOW_MS` wirkt nur im Schritt `E2E-A` von `ui-e2e.yml`, nicht in den Nightly-/M2-Coverage-Workflows.

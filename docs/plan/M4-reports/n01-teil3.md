# M4-N01 Teil 3 – Engine und Laufrahmen (Auflagen F1, F2, C16 (b), F3)

Zweig `ai/n01-teil3` (Worktree `ai-n01c`), Basis `0f2b5bde`. Bauer: Claude Opus 5.5. Stand 28.11.2026.
Gebaut und getestet nur auf dem Mac mini (`heavy.lock`), Logs unter `/Volumes/osbuild/openspider/wt/`.

## Ergebnis je Auflage

| Auflage | Commit | Ergebnis |
|---|---|---|
| F1 – Inhaltsbereich im Rendering-Modus | `e54e413d` | gebaut, grün. `worker.rs` hält das gerenderte DOM (nur mit KI-Warteschlange) bis zur Übergabe an `ai_queue::page_fields`; `page_fields` zerlegt dann den Inhaltsbereich aus dem gerenderten HTML (gesendete Felder und gespeicherte KI-Eingaben entstehen beide aus diesen `PageAiFields`). Ohne Rendering-Modus oder bei fehlgeschlagenem Rendern unverändert aus dem Antwortkörper. `ai_input::load_pages` leitet im Rendering-Modus zuerst aus `stored_rendered_html` (OUT-045) ab, sonst aus `page_html`. `from_page` blieb unverändert. |
| F2 (1) – keine Einträge während des Crawls | `2187ece9` | gebaut, grün. `queue::DecisionQueue::begin` nimmt Fragen mit `scope.segment` aus der Auswahl (Meldung in `run::notes()`); `items::mark_open` schreibt für sie keine Zeile (der Zweig `Skipped (segment)` ist entfernt). Kein Request. |
| F2 (2) – Segmente beim Laufstart | `2187ece9` | gebaut, grün. `job::run_decisions` und `job::estimate_decisions` lesen `url_segments` beim Start (`os_store::ai::suggestions::segment_url_ids`, Namen aus `crawl_meta.segments.definitions`, sonst `config.segments`) und füllen `RunItem::segments`; die Prüfung `Skipped (segment)` / `Skipped (scope)` macht weiter `decisions::exec`. Zusätzlich `Skipped (input unavailable)` für Seiten im Segment ohne Eingabe (siehe Auslegung 4). |
| F2 (3) – Ausnahme Analyse nicht abgeschlossen | `2187ece9` | im Kern gebaut, grün; **in der App nicht verdrahtet (Blocker B1)**. |
| F2 (4) – Warnzeile der CLI | `3478e6bd` | gebaut, grün. |
| F2 (5) – K4-56 (b) | `2187ece9` | gebaut, grün. Ein neuer Lauf setzt `Skipped (segment)` einer URL, die jetzt im Segment liegt, auf `Pending`; danach sendet ihn der Lauf. Nicht bei `JobConfirmation::Resume` und nicht bei `Selection::Failed`, nicht für zurückgehaltene Fragen (Ausnahme (3)). |
| C16 (b) – Bildfragen im Lauf | `2187ece9` | gebaut, grün. `items::active_questions` übernimmt eine Bildfrage nicht und meldet `<id>: Bildfragen werden in dieser Version nicht unterstützt` (Konstanten `IMAGE_QUESTIONS_UNSUPPORTED_DE/EN`) – die einzige Stelle im Laufrahmen. Die Warteschlange schreibt die Meldung in `run::notes()`, `run_decisions` liefert sie in `JobOutcome::notices` (`RunNotice::ImageUnsupported`); nur Bildfragen → `JobError::NoQuestions` mit dem Hinweis. |
| F3 – Aufbewahrung nach `end()` | `72b8aab8` | Test neu, auf macOS grün. Windows nicht geprüft (kein Push; läuft nach dem Zusammenführen in der CI). |
| Zweig-Test der App | `8e5559eb` | `crates/os-app/tests/ai_run_segments.rs`, grün (mit im Test angemeldetem Leser, siehe B1). |
| Bericht | dieser Commit | |

### Woran der Kern „Analyse abgeschlossen“ und „ausstehende Bedingung“ erkennt

* **Crawl-Analyse abgeschlossen (CRAWL-141):** `crawl_meta.analysis_state = 'completed'`. Geschrieben vom Runner der
  Crawl-Analyse (`os_analyze::analysis::persist::write_run_state`, `RunState::Completed`, „alle Teilschritte sind
  entschieden“; `run_manual` setzt `incomplete`, wenn der Crawl nicht regulär endete). Dieselbe Angabe liest die App für
  den Analyse-Status (`os_app::session::analysis`, `percent = 100`). Über `os-store` (`CrawlFile::get_meta`) lesbar,
  `os-ai` liest es selbst.
* **Ausstehende Bedingung eines Segments (CRAWL-134):** `os_analyze::segments::pending_conditions(file, cfg)` liefert
  Pfade `segments.<s>.groups.<g>.conditions.<c>` von Bedingungen auf Spalten mit `Needs::CrawlAnalysis` (Teilschritt
  nicht `Done` oder veraltet; „Link Score“ immer) bzw. `Needs::Api` (`api_status` nicht fertig). Das braucht die
  Spaltendefinitionen von `os-analyze`; `os-ai` hängt nicht daran (und `Cargo.toml` war tabu). Deshalb nimmt der
  Laufrahmen einen Leser über `os_ai::run::job::set_segment_gate(Some(SegmentGateFn))` an (prozessweit,
  `Fn(&CrawlFile, &CrawlConfig) -> Result<Vec<String>, String>`, Segmentnamen). Ohne angemeldeten Leser gilt kein
  Segment als ausstehend (die Ausnahme greift dann nicht) – Anmeldung in der App: Blocker B1.

## Tests

Neu (alle mit `// spec:`-Kennung):

| Datei | Tests | Spec |
|---|---|---|
| `crates/os-engine/tests/ai_input_render.rs` | `page_text_comes_from_the_rendered_dom_in_rendering_mode`, `derivation_after_the_crawl_prefers_the_stored_rendered_dom` | AI-032 [M4] |
| `tests/fixtures/ai/render/scenario.toml`, `dom.html` | Fixture: Inhaltsbereich entsteht per JavaScript (`RAW-PLACEHOLDER` → `RENDER-TEXT`) | – |
| `crates/os-ai/tests/run_segments.rs` | `segment_questions_get_no_entries_during_the_crawl`, `run_after_the_crawl_reads_segments_and_reevaluates_skipped_segment`, `pending_segment_conditions_hold_the_question_until_the_analysis_is_complete`, `image_questions_in_the_profile_run_in_no_ai_run` | AI-020 [M4], AI-030 [M4] |
| `crates/os-ai/tests/run_queue_retention.rs` | 3 Tests (Drain; Pause/Stopp/Abbruch; nur Speicherung), je Umbenennen+Löschen und direktes Löschen | OUT-229, AI-020 [M4], AI-032 [M4] |
| `crates/os-app/tests/ai_run_segments.rs` | `segment_question_runs_only_after_the_crawl_with_the_assignment_at_start`, `analysis_dependent_segment_waits_for_the_crawl_analysis` | AI-020 [M4], AI-030 [M4], AI-039 [M4] |
| `crates/os-cli/tests/ai_run_segments.rs` | `cli_warns_and_leaves_segment_questions_without_entries` | AI-020 [M4] |

Läufe (Mac mini):

| Log | Inhalt | Ergebnis |
|---|---|---|
| `ai-n01c-t1.log` | `cargo test -p os-engine -p os-ai --locked --no-fail-fast`; danach `os-app` (`ai_run_segments`, `ai_run_crawl`, `acceptance_d05_app`), `os-cli` (`ai_run_segments`) | os-engine + os-ai: **1576 bestanden, 0 rot, 78 ignoriert** (Bestands-Ignores, keine neuen), darin alle neuen Tests dieser Crates und `acceptance_d05_core` grün. os-app: Kompilierfehler im neuen Test (Teilverschiebung), os-cli: neuer Test rot (das Protokoll wiederholt die Warnzeile; der Filter zählte zwei) – beides Testfehler, behoben. |
| `ai-n01c-t2.log` | `os-app` (`ai_run_segments`, `ai_run_crawl`, `acceptance_d05_app`), `os-cli` (`ai_run_segments`) | 24 + 5 + 2 bestanden (os-app), 1 bestanden (os-cli), 0 rot, 0 ignoriert |
| `ai-n01c-clippy.log` | `cargo clippy --workspace --all-targets --locked -- -D warnings` | rot: `type_complexity` in `job.rs` (eigener Code), behoben mit `type Segments` (Commit „ai: Typalias …“) |
| `ai-n01c-clippy2.log` | Clippy erneut, danach `os-ai` `run_segments`, `run_job`, `run_queue` | Clippy grün (Exit 0); 4 + 9 + 7 bestanden, 0 rot, 0 ignoriert |

`cargo fmt --all --check`: grün. Abnahmetests D05 (`acceptance_d05_core`, `acceptance_d05_app`) unverändert grün.

## Geänderte Dateien außerhalb der freigegebenen Stellen

| Datei | Änderung | Grund |
|---|---|---|
| `crates/os-ai/src/run/job.rs` | über „Lesen der Segmente beim Laufstart“ hinaus: `JobOutcome::notices`, `RunNotice`, `set_segment_gate`, Konstanten `SEGMENT_AFTER_CRAWL_DE/EN`, `Skipped (input unavailable)` im Segment; `estimate_decisions` mit denselben Einträgen | Meldung „der Lauf meldet die Frage“ (F2 (3), C16 (b)) braucht einen Rückgabeweg; Voranschlag soll dieselben Einträge zählen |
| `crates/os-ai/src/run/items.rs` | Konstanten `IMAGE_QUESTIONS_UNSUPPORTED_DE/EN` neben `active_questions` | Hinweistext an einer Stelle |
| `crates/os-engine/src/worker.rs` | Feld `Analysis::rendered_dom` (und dessen Auslassung in `assemble`) | gehört zur Übergabe des gerenderten DOM an `page_fields` |

Sonst keine. Kein `Cargo.toml`, `Cargo.lock`, `os-store`, `os-app/src/**`, `apps/desktop/**`, Kataloge, `ipc/gen/**`.

## Blocker mit Diff-Vorschlag

**B1 – App: Leser der ausstehenden Segmentbedingungen anmelden und Meldungen zurückgeben** (`crates/os-app/src/commands/ai_run.rs`, Teil 2). Ohne diese Zeilen greift die Ausnahme F2 (3) in der App nicht, und die Meldungen (Bildfrage, Segment-Frage zurückgehalten) stehen nur in `os_ai::run::notes()`. Der Test `crates/os-app/tests/ai_run_segments.rs` meldet genau diesen Leser selbst an.

```diff
@@ pub fn ensure_registered(app: &App) {
     once.0.get_or_init(|| {
         super::ai_cost::register_estimator(app, Arc::new(estimate));
         super::ai_consent::register_flow_source(
             app,
             Arc::new(|cfg: &CrawlConfig| library_fields(cfg)),
         );
+        // 08 AI-020, Nachtrag 28.11.2026 (N01 E19): ausstehende Segmentbedingungen für den Laufrahmen.
+        os_ai::run::job::set_segment_gate(Some(Arc::new(|file, cfg| {
+            let pending =
+                os_analyze::segments::pending_conditions(file, cfg).map_err(|e| e.to_string())?;
+            Ok(pending
+                .iter()
+                .filter_map(|p| {
+                    let i: usize = p.strip_prefix("segments.")?.split('.').next()?.parse().ok()?;
+                    cfg.segments.list.get(i).map(|s| s.name.clone())
+                })
+                .collect())
+        })));
     });
 }
@@ fn decisions_run<'a>(app: &'a App, ctx: CallCtx, args: Value) -> BoxFuture<'a, CmdResult> {
                 Ok(json!({
                     "runId": outcome.run_id,
                     "end": format!("{:?}", outcome.end),
                     "requests": outcome.requests,
                     "statuses": outcome.statuses,
                     "unavailable": outcome.unavailable,
+                    "notices": outcome.notices.iter().map(|n| json!({
+                        "question": n.question(), "de": n.message_de(), "en": n.message_en(),
+                    })).collect::<Vec<_>>(),
```

Dazu (klein, gleiche Datei): Die Vorprüfung `active_questions(&cfg, &args.run.tasks).0.is_empty()` gibt `JobError::NoQuestions(Vec::new())` zurück und verliert damit den Hinweis bei einem Profil nur mit Bildfragen; Vorschlag `let (q, errors) = …; if q.is_empty() { return Err(job_error(JobError::NoQuestions(errors))); }`. Anzeige der Meldungen in der Oberfläche: D02/D06.

## Auslegungen

1. **„Lauf nach dem Crawl“** = jeder Lauf über `run_decisions` (App „KI-Analyse starten“, auch in der Pause). Die Spec nennt als „während des Crawls“ nur die automatische Ausführung und `mark_open`; ein Lauf in der Pause liest die Zuordnung beim Start wie nach dem Crawl (Segmente ohne ausstehende Bedingungen laufen). Bitte bestätigen.
2. **Analyse abgeschlossen** = `analysis_state = 'completed'` (siehe oben); `stale`, `incomplete`, `running` und fehlend gelten als nicht abgeschlossen.
3. **Segmentname:** `scope.segment` ist der Segmentname; Vergleich exakt (wie `decisions::exec`), nicht ohne Groß-/Kleinschreibung. `segment_id` = Position in `segments.definitions` (so schreibt `os-analyze` die Zuordnung).
4. **`Skipped (input unavailable)` im Segment:** `items::mark_unavailable`/`in_scope` lassen Segment-Fragen aus (Geltungsbereich ohne Segment); ohne Ergänzung würde eine Seite im Segment ohne gespeicherte Eingabe ohne `page_text` gesendet bzw. `Skipped (empty input)`. Ergänzt in `job.rs` für Seiten im Segment, nur über offene bzw. fehlende Einträge.
5. **K4-56 (b)** gilt nicht für „Fortsetzen“ (`JobConfirmation::Resume`, dieselbe Laufzeile) und nicht für „Fehlgeschlagene erneut anfragen“ (`Selection::Failed` sendet keine offenen Einträge; ein geöffneter Eintrag bliebe sonst ungesendet `Pending`). Der Voranschlag (`estimate_decisions`) öffnet wie der Lauf – er schreibt ohnehin die Statuszeilen der geplanten Einträge.
6. **Ohne angemeldeten Leser** (CLI, MCP, App bis B1) gilt kein Segment als ausstehend.
7. **CLI-Warnzeile:** nur mit Schalter „KI (Vorschau)“ an (ohne Schalter Verhalten von 1.0), beim Crawl und `--resume`, nicht bei `--load-crawl` ohne `--resume`. Text: `Warnung: Fragen mit Segment-Bereich laufen in der CLI in dieser Version nicht und bleiben ohne Einträge: <ids>`. Ausgegeben über `Reporter::info` mit Präfix „Warnung:“, damit sie nicht für `--strict` zählt (Kriterium „Exit-Code wie ohne die Frage“); `--quiet` unterdrückt sie.
8. **Meldung der Warteschlange** bei Segment- und Bildfragen während des Crawls: nur `run::notes()` (Diagnose); die sichtbaren Hinweise baut D06.

## Unklarheiten in der Spec (gemeldet, nicht entschieden)

* **URL verlässt das Segment nach einem erfolgreichen Eintrag:** `decisions::exec::build_wave` schreibt für jede URL außerhalb des Segments `Skipped (segment)` – auch über ein vorhandenes `Success` (Antwort wird geleert). K4-56 (b) regelt nur den Weg `Skipped (segment)` → offen. Nicht geändert (`exec` gehört nicht zu dieser Auflage), in den Tests nicht zugesichert. Frage: Bleibt ein `Success` stehen, wenn die URL das Segment verlässt?
* **Aktualität der Zuordnung beim Laufstart:** Der Lauf liest `url_segments` wie gespeichert. Ist sie veraltet (Regel geändert, ohne Neuzuordnung), gilt der alte Stand. In der App ordnet `segment.save` bzw. der Beobachter neu zu; ob `ai.decisionsRun` vorher `os_analyze::segments::refresh_if_stale` rufen soll, ist offen (wäre os-app, Teil 2).

## Nicht geprüft

* F3 unter Windows (und Linux): nur macOS; das Ergebnis der CI-Jobs `ci (windows-x64)` / `ci-tests-b (windows-x64)` steht aus.
* F1 mit echtem Chromium: der Test nutzt einen Test-Renderer, der das gerenderte DOM der Fixture liefert. Der „gesendete“ `page_text` ist über die an die Warteschlange übergebenen `PageAiFields` geprüft (aus ihnen entstehen gespeicherte und gesendete Eingabe), nicht über das Mock-Log eines App-Crawls im Rendering-Modus.
* Workspace-weiter `cargo test`, `npm`-Prüfungen: laut Auftrag nach dem Zusammenführen mit Teil 2.
* MCP (`run_decisions` ist dort ein Stub von M4-C02).

## Teil 3b – fertige Einträge außerhalb des Segments bzw. Geltungsbereichs (Nachauftrag 28.11.2026)

Entscheidungen des Orchestrators zum Bericht oben: Auslegungen 1–8 bestätigt; B1 und `refresh_if_stale` vor
`ai.decisionsRun` werden nach dem Zusammenführen mit Teil 2 gebaut. „URL verlässt das Segment nach `Success`“ ist keine
Spec-Lücke, sondern ein Fehler (08 AI-020, Nachtrag 28.11.2026, „Wiederholte Läufe“).

**Änderung** (`crates/os-ai/src/decisions/exec/mod.rs`, nur `build_wave`): Der vorhandene Eintrag des Paares (URL, Frage,
Version, Parameter) wird jetzt vor der Prüfung des Geltungsbereichs gelesen. Außerhalb des Segments bzw. des
Geltungsbereichs schreibt `build_wave` `Skipped (segment)` / `Skipped (scope)` nur, wenn keine Zeile besteht oder der
Eintrag offen ist (`Pending`, `Pending (confirmation)`, `Pending (consent)`, wie `is_open_status`). Jeder andere Status –
`Success`, `Success (cached)`, `Refusal`, alle `Skipped (…)`, Fehler, `Budget exceeded`, `Quota exceeded` und
`Pending (batch)` (läuft im Batch) – bleibt mit Antwort, Kosten und Protokollbezug unverändert. Das gilt für jede
Auswahl (`Open`, `Failed`, `All`): „Neu analysieren“ betrifft nur Einträge im Geltungsbereich. K4-56 (b) bleibt
unverändert im Laufrahmen (`run::job`, vor dem Lauf `Skipped (segment)` → `Pending` für URLs im Segment).

**Prüfung Punkt 2 (umgekehrte Richtung, `Skipped (scope)`):**
* `Skipped (scope)` über einem fertigen Eintrag: derselbe Zweig, mit behoben (z. B. eine Seite, die nach einem
  erfolgreichen Lauf nicht mehr indexierbar ist, behält ihr `Success`).
* Im Geltungsbereich: Ein fertiger Eintrag wird nur bei `Selection::All` („Neu analysieren“, gewollt) bzw. bei
  `Selection::Failed` für Fehlerstatus erneut gewählt; die Status aus Routing und Eingabe (`Skipped (no capable model)`,
  `Skipped (empty input)` …) schreibt `build_wave` erst nach der Auswahl, also nur für gewählte Einträge. Kein weiterer
  Fehler in `build_wave`.
* Außerhalb von `build_wave` gefunden: keiner. `items::mark_unavailable`, `items::mark_open` und
  `job::mark_unavailable_in_segments` schreiben nur über offene bzw. fehlende Einträge; `job::reopen_segment_skips`
  ändert nur `Skipped (segment)` (K4-56 (b)). Der Bestätigungsweg (`Pending (confirmation)`) betrifft nur gewählte
  Einträge.

**Test** (`crates/os-ai/tests/run_segments.rs`, `// spec: AI-020 [M4]`):
`finished_entry_stays_when_the_url_leaves_the_segment` – Lauf mit Segment `/products/` → `/products/1` `Success`;
Zuordnung auf `/guides/` geändert, neuer Lauf → die Zeile von `/products/1` ist gleich (Status, Antwort, Modell,
Request-Bezug), alle fünf Produkte bleiben `Success`, das Mock-Log hat genau drei neue Requests (die Ratgeber), keinen
mit der Adresse von `/products/1`; Endstand 8 `Success`, 14 `Skipped (segment)`, 3 `Skipped (scope)`.

**Bestandstests:** Keiner erwartete das Überschreiben; keiner wurde rot, keiner geändert.

**Lauf** `ai-n01c-t3b.log` (Mac mini, `heavy.lock`): `cargo test -p os-ai --locked --no-fail-fast` grün; dazu
`cargo test -p os-app --test ai_run_segments` grün; zusammen 1110 bestanden, 0 rot, 74 ignoriert (Bestands-Ignores von
os-ai). `cargo clippy --workspace --all-targets --locked -- -D warnings` Exit 0 (die Linker-Warnung `__eh_frame` stammt
vom Linker, nicht von Clippy). `cargo fmt --all --check` grün.

**Geänderte Dateien außerhalb der Freigabe:** keine.

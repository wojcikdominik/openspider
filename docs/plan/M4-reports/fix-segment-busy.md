# Fix `fix-segment-busy` – „database is locked“ beim Voranschlag nach dem Crawl

Zweig `fix/segment-busy`, Basis `main` `acd0db47`. Spec: CRAWL-134 (Segmente), 08 AI-020 [M4] (Nachtrag 28.11.2026:
Voranschlag und Lauf ordnen eine veraltete Zuordnung vorher neu zu). Kein Referenzprodukt angesehen.

## Befund

GitHub-CI (macOS): `acceptance_n01_app::e19_b_stale_assignment_is_refreshed_before_estimate_and_run` und
`::e19_segment_question_has_no_entries_during_the_crawl_and_runs_after_it` brechen in `ai.costEstimate` ab mit
`CmdError { code: Store, message_key: "err-segment", detail: "database is locked" }`. Das ist ein Produktfehler: Ein
Nutzer, der direkt nach dem Crawl (während die Crawl-Analyse noch schreibt) den Voranschlag öffnet oder „KI-Analyse
starten“ drückt, bekommt „err-segment“. Die beiden Abnahmetests sind unverändert.

## Ursache

Die Schreibstelle läuft **nicht** an der Warteschlange vorbei: `ai_run::plan_new_run`
(`crates/os-app/src/commands/ai_run.rs:296`) ruft `refresh_current` über `WriteQueue::submit_file`, die Verbindung hat
den Busy-Timeout 5 s (`crates/os-app/src/write_queue.rs:460`). Auch der Live-Beobachter der App
(`commands/segment.rs`, `on_startup`) schreibt über dieselbe Warteschlange – mit ihm gibt es kein Rennen.

Die zweite Verbindung ist ein Schreiber außerhalb der App-Warteschlange: nach `Completed` die Arbeiter der
Crawl-Analyse (CRAWL-141, je eine eigene Verbindung, `crates/os-analyze/src/analysis/runner.rs:197`) bzw. die
WAL-Rückführung nach Ende/Pause (CRAWL-126). Genau dann ist die Zuordnung auch veraltet (der Fingerabdruck in
`live_snapshot` enthält `analysis_steps`), sodass `refresh_current` wirklich neu zuordnet.

Der Fehler steckt in der Transaktion der Zuordnung (`crates/os-analyze/src/segments/mod.rs`, alter Stand Z. 224–255,
`AssignmentTransaction::start`): Sie begann mit einem äußersten `SAVEPOINT`, also einer **verzögerten** Transaktion.
`assign` liest zuerst (Regeln auswerten, `rules::evaluate_subset`, Z. 118) und schreibt dann (`DELETE FROM
url_segments`, Z. 125). Beim Hochstufen einer offenen Lesetransaktion auf Schreiben ruft SQLite den Busy-Handler nicht
auf: Hält eine andere Verbindung die Schreibsperre, kommt sofort `SQLITE_BUSY`; hat sie seit dem Lesen veröffentlicht,
`SQLITE_BUSY_SNAPSHOT` – beides „database is locked“. Der Busy-Timeout von 5 s wirkt hier nicht. Unter Last (CI-Runner)
überlappen Analyse-Commit und Zuordnung, auf dem Mac mini selten.

Dasselbe Problem hat das Projekt an anderen Stellen bereits so gelöst: `BEGIN IMMEDIATE` vor dem ersten Lesen
(`analysis/steps/images.rs:42`, `os-store/src/queries/api.rs:94`, `os-store/src/profile.rs:448`, Test
`os-analyze/tests/fix_tx_immediate.rs`).

## Änderung

### Punkt 2 – Sperre (Commit `7a1fd872` `analyze:`)

`AssignmentTransaction::start` beginnt ohne laufende Transaktion mit `BEGIN IMMEDIATE` (Commit `COMMIT`, Abbruch
`ROLLBACK`); läuft schon eine Transaktion (`segments::save`, das selbst eine `AssignmentTransaction` öffnet), bleibt es
ein Savepoint darin. Damit wartet die Zuordnung im Busy-Timeout ihrer Verbindung, und weil die Schreibsperre vor dem
Lesen genommen wird, kann kein `SQLITE_BUSY_SNAPSHOT` mehr entstehen. Keine Wiederholschleife.

Weil alle Schreibwege der Segmentzuordnung durch `assign` gehen, sind alle Aufrufer mit behoben:

| Aufrufer | Weg |
|---|---|
| `ai.costEstimate`, `ai.decisionsRun` (`plan_new_run`) | `refresh_current` → `refresh_if_stale` → `reassign` |
| `segment.reassign` | `reassign_if_stale` → `refresh_if_stale` → `reassign` |
| `segment.save`, `segment.delete` | `save` (äußere Transaktion jetzt `BEGIN IMMEDIATE`) → `reassign` (Savepoint) |
| Live-Beobachter der App | `reassign_urls` / `reassign` |
| Beobachter der CLI (`segments::observe`), `--load-crawl` (`os-cli/src/exec.rs:885/896`) | `reassign_urls` / `refresh_if_stale` / `reassign` |

Abwägung: Die Schreibsperre wird jetzt schon während der Regelauswertung gehalten (vorher erst ab dem Löschen). Die
Schreibphase (alle Zeilen von `url_segments` neu) ist ohnehin O(N); bei großen Dateien während eines Crawls wartet der
Engine-Schreiber entsprechend länger (siehe Ungeprüft).

### Punkt 3 – zum Aufruf gültige Regel (Commit `a8044056` `app:`)

- `segment.reassign` (`commands/segment.rs`): `file.config()` statt `saved_config` – ordnet direkt nach `config.set` mit
  der neuen Regel zu und schreibt nicht mehr die alte in die Konfiguration zurück (wie `plan_new_run`).
- `sidebar.segments`: prüft im Lese-Pool mit der neuen Funktion `os_analyze::segments::rules_changed`, ob die Regeln der
  Konfiguration von den Definitionen der letzten Zuordnung abweichen; wenn ja (und die Sitzung schreibbar ist), zuerst
  `refresh_current` über die Schreibwarteschlange, dann die Statistik. Sonst unverändert ein Lese-Pool-Aufruf. Nur
  geänderte **Regeln** lösen das aus; veraltete URL-/Analysefakten bleiben Sache der Live-Zuordnung (sonst würde jede
  Abfrage der Seitenleiste während des Crawls voll neu zuordnen). Die Zeilenbildung ist in `segment_rows` ausgelagert
  (unverändert).

Spec: CRAWL-134 sagt nur „Änderung der Segmente nach dem Crawl aktualisiert alle Ansichten ohne Neucrawl“ (< 5 s bei
100 000 URLs) und UI-020 „sobald der Kern die Neuzuordnung meldet“; zu `segment.reassign` und zur Seitenleiste direkt
nach `config.set` sagt die Spec nichts. Gebaut ist die vorgegebene Auslegung „es gilt die zum Aufruf gespeicherte Regel“
(wie für Voranschlag und Lauf, AI-020 Nachtrag 28.11.2026).

## Tests

| Test | Spec | Fixture | Nachweis |
|---|---|---|---|
| `os-analyze/tests/fix_segment_busy.rs::refresh_current_waits_for_a_held_write_lock_instead_of_failing_busy` | CRAWL-134, AI-020 [M4] | `tests/fixtures/onpage-m2-images/analysis/facts.sql` | rot gegen vorher (s. u.) |
| `…::reassign_if_stale_waits_for_a_held_write_lock_instead_of_failing_busy` | CRAWL-134 | dto. | dto. |
| `…::incremental_live_assignment_waits_for_a_held_write_lock_instead_of_failing_busy` | CRAWL-134 | dto. | dto. |
| `…::save_waits_for_a_held_write_lock_instead_of_failing_busy` | CRAWL-134 | dto. | dto. |
| `os-app/tests/segment_current_rule.rs::segment_reassign_right_after_a_rule_change_uses_the_rule_stored_now` | CRAWL-134, AI-020 [M4] | `tests/fixtures/ai/site/` | dto. |
| `…::sidebar_right_after_a_rule_change_shows_the_rule_stored_now` | CRAWL-134, AI-020 [M4] | dto. | dto. |

Deterministik der Sperr-Tests (ohne Schlafen): Eine zweite Verbindung hält `BEGIN IMMEDIATE` mit einem Schreibvorgang.
Die geprüfte Verbindung bekommt statt des Busy-Timeouts einen Busy-Handler, der beim ersten Aufruf die Sperre freigibt
(Kanal zum Halter, wartet auf dessen `COMMIT`) und SQLite erneut versuchen lässt. Alter Stand: der Handler wird beim
Hochstufen nie gerufen → sofort „database is locked“, `waited == 0`. Neuer Stand: `BEGIN IMMEDIATE` ruft den Handler,
danach gelingt die Zuordnung, und der Schreibvorgang des Halters bleibt erhalten.

App-Tests: Ein eigener Auftrag hält die Schreibwarteschlange an, damit die Live-Zuordnung (Takt 250 ms, schreibt nur
über die Warteschlange) den Zustand nicht vorher bereinigt. Für `segment.reassign` wird die neue Regel im angehaltenen
Auftrag erst bei der Freigabe veröffentlicht (bis dahin sieht der Beobachter nur die alte), der Befehl ist dann schon
eingereiht. Für die Seitenleiste ist die Regel vorher gespeichert; ein Ergebnis, das vor der Freigabe kommt (2 s
Wartezeit), kann nur aus der alten Zuordnung stammen, das korrigierte Verhalten braucht die Warteschlange und kommt erst
nach der Freigabe.

## Läufe (Mac mini, `--locked`)

Rot gegen den alten Stand (neue Tests, Quellen von `acd0db47`):

- `cargo test -p os-analyze --test fix_segment_busy`: 0 passed, 4 failed – drei mit
  `Err(Sql(SqliteFailure(Error { code: DatabaseBusy, extended_code: 5 }, Some("database is locked"))))
  (Busy-Handler 0-mal)` (genau der CI-Fehler), `reassign_if_stale` mit `None` statt `Some(16)`.
- `cargo test -p os-app --test segment_current_rule`: 0 passed, 2 failed – `segment.reassign`: Konfiguration der Datei
  danach wieder „Produkte“ (`/products/`) statt „Ratgeber“; Seitenleiste: `[("Produkte", 5), (null, 28)]`.

Grün mit der Änderung:

| Lauf | Ergebnis |
|---|---|
| `cargo fmt --all --check` | 0 |
| `cargo clippy -p os-store -p os-analyze -p os-ai -p os-app --all-targets --locked -- -D warnings` | 0 |
| `cargo test -p os-analyze --locked` | 923 passed, 0 failed, 21 ignored |
| `cargo test -p os-store --locked` | 347 passed, 0 failed, 10 ignored |
| `cargo test -p os-app --locked --no-fail-fast` (vollständig) | 969 passed, 0 failed, 7 ignored |
| `cargo test -p os-app --locked --test acceptance_n01_app`, 20-mal hintereinander | 20/20 grün, je 11 passed (5,38–5,69 s) |
| dazu einzeln: `segments_rules` 15 passed/1 ignored, `ai_run_segments` 8 passed, `segment_current_rule` 2 passed, `fix_segment_busy` 4 passed | grün |

Die 20 Wiederholungen liefen auf dem Mac mini ohne Parallellast; das ursprüngliche Rennen trat dort auch vorher nicht
auf. Beleg für die Ursache sind die deterministischen Tests, nicht die Wiederholungen.

## Geänderte Dateien

| Datei | Änderung |
|---|---|
| `crates/os-analyze/src/segments/mod.rs` | `AssignmentTransaction`: `BEGIN IMMEDIATE` ohne laufende Transaktion, sonst Savepoint; neue Funktion `rules_changed` |
| `crates/os-app/src/commands/segment.rs` | `segment.reassign` mit `file.config()`; `sidebar.segments` ordnet bei geänderten Regeln zuerst neu zu, Zeilenbildung in `segment_rows` |
| `crates/os-analyze/tests/fix_segment_busy.rs` | neu, 4 Tests |
| `crates/os-app/tests/segment_current_rule.rs` | neu, 2 Tests |
| `docs/plan/M4-reports/fix-segment-busy.md` | dieser Bericht |

Kein Manifest, kein Lockfile, keine neue Abhängigkeit, `os-store` unverändert.

## Ungeprüft / Hinweise

- Die CI-Konstellation selbst (welcher Analyse-Schritt bzw. die WAL-Rückführung im konkreten Lauf die Sperre hielt) ist
  nicht nachgestellt; der Mechanismus (Hochstufen ohne Busy-Handler) ist durch die Tests belegt, beide Kandidaten
  schreiben auf eigenen Verbindungen.
- Hält ein fremder Schreiber die Sperre länger als 5 s (Busy-Timeout der Warteschlange, K-20), scheitert die Zuordnung
  weiterhin – jetzt nach Warten, wie jede andere Schreibstelle der App. Lange Analyse-Commits auf großen Dateien
  (Link Score u. a. unter `BEGIN IMMEDIATE`) sind nicht gemessen.
- Umgekehrt hält eine volle Neuzuordnung die Schreibsperre jetzt auch während der Regelauswertung; bei sehr großen
  Dateien während eines Crawls (Engine-Schreiber mit Busy-Timeout 5 s) nicht gemessen. Benchmark
  `segments_rules::reassign_one_million_urls_within_spec_budget` (ignoriert) nicht gelaufen.
- `sidebar.segments` in einer nur lesend geöffneten Sitzung zeigt weiter die gespeicherte Zuordnung (kann nicht
  zuordnen).
- Voller Workspace-Lauf: über die CI.

## Nacharbeit 29.11.

Befund der unabhängigen Abnahme: `sidebar.segments` las über `ReadPool::run_with` ohne Lesetransaktion. Prüfung
`rules_changed` (zwei Abfragen) und Statistik (Gesamtzahl, je Segment Bitmap und Gruppierung, „Kein Segment“) liefen auf
verschiedenen Ständen. Schreibt eine Zuordnung dazwischen, galt „Summe der Segmentzähler + Kein Segment = interne URLs“
(CRAWL-134) für diesen Aufruf nicht. Außerdem konnte `rules_changed` Regeln und Definitionen aus zwei Ständen sehen und
grundlos über die Warteschlange neu zuordnen.

### Änderung

- `crates/os-app/src/commands/segment.rs`, `sidebar`: `run_with(key, ctx.cancel, …)` → `run_snapshot(key, …)`. Prüfung und
  Statistik laufen in einem `BEGIN DEFERRED … ROLLBACK` (`pool.rs` Z. 224 ff.). Der Abbruch wirkt weiter: `dispatch` setzt
  `ctx.cancel` als Marke des Aufrufs (`runtime/mod.rs` Z. 437–442, `with_cancel`), `run_snapshot` liest sie über
  `current_cancel()`, prüft sie vor dem Start und registriert den Interrupt der Verbindung.
- Dieselbe Ein-Zeilen-Umstellung in `segment.rs`, `preview`: Die Regelauswertung der Vorschau besteht ebenfalls aus
  mehreren Abfragen auf URL-Fakten. Die Marke ist dort das Token der Operation (`Ops::spawn` läuft unter
  `with_cancel(token)`, `ops.rs` Z. 193–208), also dasselbe, das vorher an `run_with` ging.

### Weitere Segment-Lesewege mit derselben Schwäche (nicht in `segment.rs`, nicht geändert)

- `crates/os-app/src/commands/sidebar_ext.rs` `site_structure` mit Segmentfilter: `run_with` →
  `aggregates::scoped::collect` (mehrere Abfragen über `SegmentFilter::population_sql`), ohne Lesetransaktion.
- `crates/os-export/src/segment.rs` (Exporte je Segment, OUT-011/OUT-130) und `os-export/src/reports/sidebar.rs`: keine
  eigene Lesetransaktion in den Funktionen. Ob die Aufrufer (App-Export, CLI) eine öffnen, habe ich nicht geprüft.
- Nicht betroffen: `os-analyze/src/graph/load.rs` liest in einer Transaktion (`tx.prepare`). Die Tabellenansichten
  (`os-app/src/views`) arbeiten mit versionierten Sitzungen; das habe ich nicht vertieft geprüft.

### Test

`crates/os-app/tests/segment_sidebar_snapshot.rs::sidebar_counts_come_from_one_assignment_while_another_connection_reassigns`
(`// spec: CRAWL-134`, Fixture `tests/fixtures/ai/site/`). Deterministisch geht es ohne Eingriff in fremde Dateien nicht.
Ein Haken zwischen zwei Abfragen der Statistik bräuchte eine Stelle im Lese-Pool (`pool.rs`) oder in
`os_analyze::segments::statistics`, an die der Test nicht herankommt. Gebaut ist der bestmögliche Test:

- Eine zweite Verbindung ordnet ununterbrochen abwechselnd mit vertauschten Regeln zu. Einmal ist A = `/products/` und
  B = `/guides/`, einmal umgekehrt. Jeder Stand hat dieselbe Summe 33, die Mischung zweier Stände nicht (5 + 5 oder
  3 + 3).
- Währenddessen wird die Seitenleiste 200-mal abgefragt.
- Fehlbefund sind gemischte Summen und gescheiterte Aufrufe.

Mit Schnappschuss ist ein gemischter Aufruf ausgeschlossen, die Richtung „grün“ ist also deterministisch. Ohne
Schnappschuss ist ein Fehlbefund sehr wahrscheinlich, aber nicht garantiert.

Rot gegen `a8044056`, 3 von 3 Läufen:

| Lauf | gescheiterte Aufrufe | gemischte Summen | Beispiel |
|---|---|---|---|
| 1 | 7 | 1 | `[("A", 5), ("B", 5), (null, 25)]` |
| 2 | 9 | 4 | `[("A", 3), ("B", 3), (null, 25)]` |
| 3 | 13 | 1 | – |

Die gescheiterten Aufrufe melden `err-db-busy`, „database is locked“: `rules_changed` sah Regeln und Definitionen aus zwei
Ständen und ordnete grundlos über die Warteschlange neu zu. Diese Neuzuordnung scheiterte am Dauerschreiber nach 5 s.

Grün mit der Änderung: 5 von 5 Läufen (dazu 3 weitere im ersten Durchgang).

### Läufe (Mac mini, `--locked`)

| Lauf | Ergebnis |
|---|---|
| `cargo fmt --all --check` | 0 |
| `cargo clippy -p os-analyze -p os-app --all-targets --locked -- -D warnings` | 0 |
| `cargo test -p os-app --locked --no-fail-fast` (vollständig) | 970 passed, 0 failed, 7 ignored |

Bestehende Tests unverändert.

## Nacharbeit 2 (30.11.)

Zweig `fix/segment-busy-2` von `main` `9312ae5a`. Befund: Unter Windows war
`acceptance_fix_segment_busy_ai::estimate_under_a_foreign_write_lock_waits_and_uses_the_current_rule_like_the_run` rot
(Z. 229). Nach dem Voranschlag stand die Zuordnung auf der alten Regel: fünf `/products/`-URLs statt drei `/guides/`-URLs.

### Ursache (Stand `9312ae5a`)

Regeln und „veraltet“-Prüfung wurden **vor** der Schreibsperre gelesen. Erst `assign` nahm mit `BEGIN IMMEDIATE` die Sperre
und schrieb danach die mitgegebene Regel als Definitionen **und in die Konfiguration**. Betroffen waren diese Stellen:

| Stelle | Was vor der Sperre gelesen wurde |
|---|---|
| `os-analyze/src/segments/mod.rs` Z. 79–81 (`refresh_current`) | `let cfg = file.config()` |
| `os-analyze/src/segments/mod.rs` Z. 64–71 (`refresh_if_stale`) | `live_snapshot` und Fingerabdruck |
| `os-analyze/src/segments/mod.rs` Z. 105–106 (`reassign_urls`) | `saved_config`-Vergleich |
| `os-analyze/src/segments/mod.rs` Z. 117 (`assign`) | — (hier erst die Sperre) |
| `os-analyze/src/segments/mod.rs` Z. 144–148 (`assign`) | — (schreibt `cfg.segments` in die Konfiguration, wenn sie abweicht) |
| `os-app/src/commands/segment.rs`, Live-Beobachter der App (`let cfg = file.config()` vor `reassign`/`reassign_urls`) | Regeln |
| `os-app/src/commands/segment.rs`, `segment.reassign` (`f.config()` vor `reassign_if_stale`) | Regeln |
| `os-analyze/src/segments/live.rs` Z. 76 (Beobachter der CLI) | Regeln |
| `os-cli/src/exec.rs` Z. 851/885/896 (`--load-crawl`) | Regeln |

Ablauf im Abnahmetest:

1. Die fremde Verbindung ändert die Regel und hält danach die Sperre.
2. Der Live-Beobachter der App hatte die Datei kurz vorher als veraltet erkannt (Crawl-Analyse gerade beendet). Sein
   Auftrag in der Schreibwarteschlange las die **alte** Regel und wartete in `assign` auf die Sperre.
3. Nach der Freigabe ordnete er mit der alten Regel zu und **überschrieb die neue Regel in der Konfiguration** mit der
   alten.
4. `ai.costEstimate` stand dahinter in der Warteschlange. Er fand die Zuordnung „frisch“ und änderte nichts.

Es hängt also an der Reihenfolge Beobachter → Voranschlag; auf schnellen Rechnern ist das selten. Die Konfiguration wurde
tatsächlich überschrieben, die Nutzeränderung ging also verloren. Das verletzt CRAWL-134, Nachtrag 29.11.2026 (1).

Auch ohne vorherige Veraltung war `refresh_current` falsch. Es stellte vor der Sperre „frisch“ fest (Fingerabdruck mit der
alten Regel), kehrte ohne Zuordnung zurück und ließ Konfiguration (neu) und Zuordnung (alt) auseinanderlaufen.

### Änderung

- **`os-analyze/src/segments/mod.rs`:** Neu ist die interne Regelquelle `Rules::{Given(cfg), Stored}`. `Stored` wird erst
  **innerhalb** der Schreibtransaktion aufgelöst (`assign` Z. 185 f., `reassign_batch` Z. 167 f.). Die
  „veraltet“-Prüfung läuft in `refresh` (Z. 146 ff.) nach `BEGIN IMMEDIATE`, die Zuordnung darin als Savepoint.
- **Neue öffentliche Funktionen:** `reassign_current`, `reassign_urls_current`, `reassign_current_if_stale`.
  `refresh_current` nutzt jetzt `Stored`. Nur `reassign`, `reassign_urls`, `refresh_if_stale` und `reassign_if_stale`
  behalten die vom Aufrufer gegebene Regel; das braucht `segment.save` (neue Regel des Nutzers) und das brauchen
  bestehende Tests.
- **Umgestellte Aufrufer auf die Varianten mit der gespeicherten Regel:**
  - App-Beobachter in `segment.rs`: inkrementell `reassign_urls_current`, sonst `refresh_current`. Damit fällt die
    endgültige „veraltet“-Entscheidung unter der Sperre.
  - `segment.reassign` in `segment.rs`: `reassign_current_if_stale`.
  - CLI-Beobachter in `live.rs`.
  - `os-cli/src/exec.rs` beim `--load-crawl`: `refresh_current` und `reassign_current`. Das ist ein Pfad außerhalb des
    üblichen Pakets, ausdrücklich beauftragt: „… und die CLI“.
- **Nicht nötig:**
  - `plan_new_run` ruft bereits `refresh_current`.
  - `sidebar.segments` prüft im Schnappschuss und ruft danach `refresh_current`.
  - `save` gibt die neue Regel ausdrücklich mit.
- Kein Schlafen, keine Wiederholschleife. Kosten: `refresh_current` nimmt jetzt auch bei frischer Zuordnung kurz die
  Schreibsperre (Prüfung unter der Sperre).

### Aufrufer in `os-app`: was vor dem Auftrag gelesen und danach als Wahrheit genommen wird

- **`ai_run.rs` `plan_new_run`:** Die Sitzungskonfiguration `s.config` bestimmt `uses_segments` (Bereich der Fragen,
  keine Segmentregel) und ist die Konfiguration des Auftrags. Die Zuordnung liest der Lauf beim Start aus `url_segments`
  und `segments.definitions` (`os-ai/src/run/job.rs` `segment_names`), also aus der Datei. **Hinweis, nicht geändert:**
  Der Leser der ausstehenden Bedingungen (`ensure_registered`, `pending_conditions(file, cfg)`) nimmt die Segmentnamen
  aus `cfg.segments`, also der Sitzungskonfiguration. Hat eine fremde Verbindung die Regel geändert, ohne dass die
  Sitzung davon weiß, können diese Namen von denen der Datei abweichen. Das liegt außerhalb von `segment.rs` und
  `ai_run::plan_new_run` und ist eine Entscheidung für den Laufrahmen.
- **`segment.rs` `reassign`:** behoben (siehe oben).
- **`segment.rs` `sidebar`:** liest Prüfung und Statistik in einem Schnappschuss. Die Neuzuordnung danach liest die Regel
  unter der Sperre; das zweite Lesen ist wieder ein Schnappschuss. Stimmig.
- **App-Beobachter:** Die Vorprüfung „frisch“ außerhalb der Sperre spart nur Arbeit. Die Entscheidung trifft jetzt
  `refresh_current` unter der Sperre.

### Tests

`crates/os-analyze/tests/fix_segment_busy_rules.rs` (`// spec: CRAWL-134`, zwei davon auch `AI-020 [M4]`, Fixture
`onpage-m2-images`). Der Aufbau ist deterministisch ohne Schlafen:

- Eine zweite Verbindung nimmt `BEGIN IMMEDIATE`, schreibt **darin** die neue Regel in die Konfiguration und schreibt beim
  ersten Aufruf des Busy-Handlers der prüfenden Verbindung fest.
- Danach wird in einem Lese-Schnappschuss geprüft: Konfiguration = neue Regel, Definitionen = Konfiguration,
  Zuordnung = Vorschau der Regel.

| Test | Gegen `9312ae5a` | Mit Änderung |
|---|---|---|
| `refresh_current_waiting_for_a_lock_uses_the_rule_committed_meanwhile` (Zuordnung vorher frisch) | **rot**: Zuordnung `[1, 2]` (alte Regel `.html`), Busy-Handler 0-mal, also „frisch“ vor der Sperre festgestellt | grün |
| `refresh_current_waiting_for_a_lock_never_writes_the_older_rule_back` (Zuordnung vorher veraltet) | **rot**: Konfiguration danach `.html` statt `.png`, die alte Regel wurde **zurückgeschrieben** | grün |
| `reassign_current_if_stale_waiting_for_a_lock_uses_the_rule_committed_meanwhile` | neue Funktion, nicht rot nachweisbar | grün |
| `live_assignment_waiting_for_a_lock_uses_the_rule_committed_meanwhile` (`reassign_current`, `reassign_urls_current`) | neue Funktionen, nicht rot nachweisbar | grün |

Den Windows-Fall habe ich auf dem Mini nachgestellt: `acceptance_fix_segment_busy_ai` 30-mal unter
`nice -n 19 … -- --test-threads=8`, dazu 8 CPU-Lastprozesse (`yes`).

| Stand | Ergebnis |
|---|---|
| `9312ae5a` | **5 von 30 rot**, genau der Windows-Befund (Z. 229, fünf `/products/` statt drei `/guides/`) |
| mit Änderung | 30 von 30 grün |

Die Abnahmetests `acceptance_fix_segment_busy*` sind unverändert.

### Läufe (Mac mini, Baum `wt/ai-s02`, `--locked`)

| Lauf | Ergebnis |
|---|---|
| `cargo fmt --all --check` | 0 |
| `cargo clippy -p os-analyze -p os-app -p os-cli --all-targets --locked -- -D warnings` | 0 |
| `cargo test -p os-analyze --locked` | 934 passed, 0 failed, 21 ignored |
| `cargo test -p os-app --locked --no-fail-fast` (vollständig) | 1005 passed, 0 failed, 7 ignored |
| `cargo test -p os-cli --locked --test segment_load` | 1 passed |
| `os-analyze` `acceptance_fix_segment_busy`, 20-mal | 20/20 |
| `os-app` `acceptance_fix_segment_busy`, 20-mal | 20/20 |
| `os-app` `acceptance_fix_segment_busy_ai`, 20-mal | 20/20 |
| `os-app` `acceptance_fix_segment_busy_ai`, unter Last 30-mal (s. o.) | 30/30 |

### Geänderte Dateien

| Datei | Änderung |
|---|---|
| `crates/os-analyze/src/segments/mod.rs` | Regelquelle `Rules`, Prüfung und Regeln unter der Sperre; `reassign_current`, `reassign_urls_current`, `reassign_current_if_stale` |
| `crates/os-analyze/src/segments/live.rs` | CLI-Beobachter mit der gespeicherten Regel |
| `crates/os-app/src/commands/segment.rs` | App-Beobachter und `segment.reassign` mit der gespeicherten Regel |
| `crates/os-cli/src/exec.rs` | `--load-crawl`: `refresh_current`/`reassign_current` |
| `crates/os-analyze/tests/fix_segment_busy_rules.rs` | neu, 4 Tests |

### Ungeprüft

- Windows selbst: über die CI.
- `refresh_current` nimmt die Schreibsperre jetzt auch, wenn nichts zu tun ist. Bei Voranschlag/Lauf und Seitenleiste
  (nur bei geänderter Regel) ist das unkritisch; während eines Crawls neben dem Engine-Schreiber ist es nicht gemessen.
- Leser der ausstehenden Segmentbedingungen mit der Sitzungskonfiguration (siehe Hinweis oben).

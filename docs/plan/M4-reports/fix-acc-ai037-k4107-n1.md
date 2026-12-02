# fix-acc-ai037-k4107-n1 – Befunde A-1 und B-1 der Abnahme ai037-k4107, Härtung K4-107

Stand 02.12.2026, Zweig `fix/acc-ai037-k4107-n1` auf `int/w6k-1202`. Abnahmedateien aus `acc/ai037-k4107` unverändert
übernommen (Commit `57ce6dcc`).

## Befund A-1: Ursache

Der KI-Lauf schreibt Einträge und Antworten ausschließlich über `os_store::ai::answers`:

- Einträge `Pending` beim Laufstart und Status ohne Request: `answers::upsert_all` (Aufrufer `os-ai/src/run/job.rs:298, 385`,
  `run/items.rs:263, 319`, `decisions/exec/mod.rs:645, 844, 1155`);
- verarbeitete Antworten: `answers::commit_response` (`decisions/exec/mod.rs:1114`), eine Transaktion je Antwort.

Keiner dieser Wege hat `crawl_meta.change_seq` erhöht oder `urls.change_seq` gestempelt (anders als
`ai::suggestions::mark_changed` für „AI Suggestions“). Daran hängen aber alle Zwischenspeicher:

- `os-analyze/src/views/facts.rs`: `version(file)` = (`crawl_id`, `change_seq`, Analyse-Stempel); `with_entry` behält die
  Stücke im Speicher, `stored` die Stücke in `view_cache`, solange dieser Stand gleich ist → Filterzähler
  (`catalog.filterCounts`), rechte Übersicht (`sidebar.overview`), Issues;
- `os-app/src/commands/sidebar/counts.rs`: gemeinsame Zählung je `change_seq`;
- `os-app/src/views/mod.rs`: `TabView::cached` (veröffentlichter Stand gilt bei gleichem `change_seq`/Stempel) und die Pflege
  offener Ansichten über den Änderungsfeed (`session::feed` → `queries::changed_since`, liest `urls.change_seq`);
- abgeleitete Stände: Segmentzuordnung (`segments.assignment_seq`), `export.view` (Versionsvergleich).

Die Zellen der Ansicht „All“ und die Exporte lesen `ai_answers` beim Lesen direkt und waren deshalb aktuell; Filterbitmaps
und Zähler blieben auf dem Stand der ersten Zählung. Die Schwellwertänderung zählte nur „AI Decisions“ neu (Signatur),
daher dort `Pending` richtig 22 mitten im Lauf, danach wieder veraltet.

Dieselbe Quelle (`ai_answers`) nutzen nur `tabs/ai_decisions.rs` (Tab „AI Decisions“ und die KI-Spalten/Filter im Tab
„Internal“ über `question_columns`) und Formatierung/Adapter in os-ai. „AI Suggestions“ (`ai_suggestions`) meldete sich
schon über `mark_changed`. Weitere KI-Tabellen (`ai_prompt_results`, `ai_link_suggestions`, `ai_redirect_map`,
`ai_embeddings`) speisen keinen Tab.

## Änderung

- **A-1 (`crates/os-store/src/ai/answers.rs`):** `upsert`, `upsert_all` und `commit_response` melden die URLs der geschriebenen
  Zeilen in derselben Transaktion an den Änderungsfeed (`mark_answered` → `suggestions::mark_changed`): `change_seq` steigt
  einmal je Schreibvorgang, `urls.change_seq` der (deduplizierten) URLs erhält den neuen Wert. Ein gescheiterter Commit meldet
  nichts. Damit gelten Antworten wie jede andere Datenänderung: neue Version → Zähler/Übersicht/Issues exakt neu, offene
  Ansichten über den Feed gepflegt (über `CHANGE_LIMIT` Neuaufbau). Keine Pollschleife, keine Entwertung beim Lesen. Die
  Optimierung aus `fix/ai037-zeitbudget` (Schwellwertänderung ändert `change_seq` nicht, nur „AI Decisions“ neu gezählt)
  bleibt unberührt.
- **B-1 (`crates/os-app/src/views/mod.rs`):** Jeder erfolgreich veröffentlichte Aufbau (`TabView::build`, also `view.update`
  bzw. neue Abfrage) zählt `queries` hoch und ruft `queried_anew`: `Throttle::default()`, ein wartender Pflegelauf wird über
  `wake` geweckt; war die Ansicht ausgesetzt, protokolliert sie hier „Aktualisierung der Ansicht fortgesetzt“ (einmal je
  Episode, der nächste erfolgreiche Lauf schreibt keinen zweiten Eintrag). Ein Lauf der alten Abfrage, der erst nach der neuen
  Abfrage scheitert, drosselt die neue nicht (Vergleich `queries`, die zurückgelegten Änderungen werden sofort angewendet).
  Zusätzlich prüft der wartende Lauf nach dem Scharfschalten von `woken`, ob die Pause inzwischen beendet wurde (verpasstes
  Wecken).
- **Härtung:** `Pending::bound` – über `CHANGE_LIMIT` IDs wird eine zurückgelegte Liste zum Neuaufbau (`reset = true`, IDs
  leer). Angewendet nach einem Fehlschlag (`retained` + neuere Änderungen) und in `enqueue` beim ersten Aufbau wie bisher und
  neu im ausgesetzten Zustand. Kommentar „at most the feed's batch“ berichtigt.
- **Spec `docs/spec/05-ui.md` UI-018, Nachtrag K4-107:** zwei Sätze als „Entscheidung des Orchestrators 02.12.2026“ (neue
  Abfrage beendet Pause und Aussetzen, Protokoll in diesem Moment; Zählweise „genau ein weiterer Versuch“).
- **`CLAUDE.md`:** Halbsatz im Absatz „Zeitbudgets“ zu Release-Profil-Budgets und `scripts/ci/zeitbudget-release.sh`.

## Tests

| Test | Spec | Prüft |
|---|---|---|
| `os-store` `ai::answers::tests::answer_writes_report_their_urls_to_the_change_feed` | AI-039 [M4], UI-018 | `upsert_all`/`commit_response`/`upsert` erhöhen `change_seq` einmal, `changed_since` liefert die URLs; gescheiterter Commit meldet nichts |
| `os-app` `tests/ai_answers_change_feed.rs` `answers_of_a_run_renew_counts_and_filter_rows` | AI-039 [M4], AI-037 [M4], UI-018 | ai-mock, Lauf mit gehaltenem Request: `Pending` in `catalog.filterCounts`, `sidebar.overview` und neu geöffneter Filteransicht = Stand der Datei vor, mitten in und nach dem Lauf |
| `os-app` `views::pending_bound_tests::kept_changes_above_the_feed_limit_become_one_rebuild` | UI-018 | Grenze `CHANGE_LIMIT` der zurückgelegten Liste |

## Dateien

| Datei | Art |
|---|---|
| `crates/os-app/tests/acceptance_ai037_counts.rs`, `crates/os-app/tests/acceptance_k4_107.rs`, `docs/plan/M4-reports/ai037-k4107-tests.md` | fremd (Abnahme), unverändert übernommen |
| `crates/os-store/src/ai/answers.rs` | geändert (A-1 + Unit-Test) |
| `crates/os-app/src/views/mod.rs` | geändert (B-1, Härtung, Unit-Test) |
| `crates/os-app/tests/ai_answers_change_feed.rs` | neu |
| `docs/spec/05-ui.md` | geändert (UI-018 Nachtrag K4-107) |
| `CLAUDE.md` | geändert (Absatz Zeitbudgets) |
| `docs/plan/M4-reports/fix-acc-ai037-k4107-n1.md` | neu (dieser Bericht) |

Keine neue Abhängigkeit, keine Manifeständerung, `Cargo.lock` unverändert.

## Läufe (Mac mini, `heavy.lock`, Baum `wt/ai-d03`)

Ein Lauf je Log, Zeiten aus `date`. Vor jedem Lauf `df -g`: 100 GB bzw. 92 GB frei.

| Lauf | Zeit (date) | Schritt | Exit | Ergebnis |
|---|---|---|---|---|
| run1 | 09:23:27–09:23:32 | `cargo fmt --all --check` | 0 | |
| run1 | 09:23:32–09:24:30 | `cargo clippy --locked --workspace --all-targets -- -D warnings` | 0 | |
| run1 | 09:24:30–09:24:39 | os-store `--lib -- ai::` | 0 | grün (inkl. neuer Unit-Test) |
| run1 | 09:24:39–09:25:03 | os-analyze `--lib -- ai_decisions facts` | 0 | grün |
| run1 | 09:25:03–09:31:38 | os-ai (alle Ziele) | 0 | grün |
| run1 | 09:31:38–09:32:31 | os-app `--lib -- views::` | 0 | grün (inkl. `pending_bound_tests`) |
| run1 | 09:32:31–09:36:12 | os-app `acceptance_ai037_counts`, `acceptance_k4_107`, `view_maintenance_throttle`, `ai037_zeitbudget`, `ai_answers_change_feed` | 0 | 12/12, 10/10, 6/6, 1/1 (Budget im Dev-Profil ignoriert), 1/1 |
| run1 | 09:36:12–09:40:45 | os-app, 18 Ziele per grep (unten) | 0 | alle grün, keine `FAILED`/`panicked` |
| run2 | 09:40:56–09:47:13 | `scripts/ci/zeitbudget-release.sh -- --nocapture` (Release-Bau 6 min 01 s) | 0 | AI-037: **1,068 s** < 3 s |

Vorher rote Abnahmetests jetzt grün: `acceptance_ai037_counts::threshold_change_while_answers_arrive`,
`acceptance_ai037_counts::answers_after_a_mid_run_observation_without_threshold_change`,
`acceptance_k4_107::new_query_during_pause_is_not_held_by_the_old_pause`.

Messwerte AI-037 (Release, Mac mini, 100.000 URLs / 300.000 Antworten): kalt 4,326 s (Filterzähler aller Tabs 4,245 s);
Schwellwertänderung `config.set` 0,004 s, gesamt bis Spalten + erste Seite + Filterzähler 1,068 s. `target/release` bleibt
stehen.

Ziele per grep (Aufrufer von `ai.decisionsRun`, `view.update`, Ansichtspflege): os-app `ai_decisions_run`,
`ai_decisions_run_status`, `ai_run_app`, `ai_run_session`, `ai_run_segments`, `ai_run_crawl`, `acceptance_d02a_app`,
`acceptance_d02b_app`, `acceptance_d03_run`, `acceptance_d05_app`, `acceptance_fix_segment_busy_ai`,
`acceptance_fix_segment_busy_rules_ai`, `ai_suggest_mismatch_threshold`, `acceptance_v01b_scope`, `cmd_view_session`,
`cmd_view_basic`, `b4_view_range`, `stub_views`; os-ai komplett; os-store `--lib ai::`; os-analyze `--lib ai_decisions facts`;
os-app `--lib views::`.

## Offene Punkte

- Jede Antwort ist jetzt ein neuer Datenstand. Ohne laufenden Crawl zählen Übersicht/Filterzähler exakt je Version neu (wie
  bisher bei „AI Suggestions“ und Analyse-Schritten); bei sehr großen Crawls und schnellen Antworten kann eine offene
  Übersicht während eines KI-Laufs öfter voll zählen. Eine Drossel wie beim laufenden Crawl (`Throttle` in
  `sidebar/counts.rs`) oder inkrementelles Zählen wäre eine eigene Entscheidung.
- `export.view` mit einer Version von vor einer Antwort meldet während eines KI-Laufs „veraltet“ (wie während eines Crawls).
- Ein eigener App-Test für B-1 über die Logdatei fehlt; abgedeckt durch `acceptance_k4_107::new_query_during_pause_is_not_held_by_the_old_pause`
  und `recovery_shows_the_fresh_state_and_logs_each_episode_once`.

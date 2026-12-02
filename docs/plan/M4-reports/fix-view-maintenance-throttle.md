# Fix `fix/view-maintenance-throttle` – gedrosselte Ansichtspflege nach einem gescheiterten Versuch (K4-107)

Zweig `fix/view-maintenance-throttle` von `main` (3e6547c7), Worktree `openspider-wt/fix-view-maintenance-throttle`.
Anlass: Absturzbericht RIFCV7GG (1.0.1, Windows), 200 × „View maintenance failed … err-search-timeout“ im 2-s-Takt.

## 1. Gegenprüfung des Befunds

Bestätigt, mit Präzisierungen:

- Kette: `views::on_change` → `TabView::enqueue` → `start_worker`; die Schleife nahm je Durchgang den gesammelten Stapel,
  protokollierte einen Fehler nur (`tracing::warn!("View maintenance failed")`) und nahm sofort den nächsten Stapel –
  ohne Pause, ohne Grenze. Ein Fehler verwarf den Stapel; angetrieben wurde die Schleife von den Änderungen des
  laufenden Crawls (jeder fällige Poll liefert einen neuen Stapel).
- `apply_changes` (`os-analyze/src/views/session/mod.rs`) setzt selbst `q.search = None`; die Suche wird erst im
  anschließenden `materialize` über den ganzen Crawl neu ausgewertet (`spec.search.is_some()` …, `SearchFilter::bitmap`
  in `search/view.rs`). Die Frist entsteht dort aus `Instant::now()` + `search_budget(...)` (mindestens 2 s), unabhängig
  von der injizierbaren Uhr der App.
- Nur `SearchError::Deadline` wird zu `err-search-timeout` (`commands/catalog.rs::view_error`); das gilt auch für den
  Fristriss einer Regex (Budget 3–10 s). Die **Schrittgrenze einer Regex** (`BacktrackLimitExceeded` →
  `SearchError::StepLimit`, `search/eval.rs` in `matches`) endet als `err-view-query` (`InvalidInput`) und lief durch
  dieselbe Schleife – ein voller Durchgang je Änderung bis zur ersten Zeile, die die Grenze reißt. Gemeldet, vom
  Orchestrator entschieden: gleiche Drossel für jeden gescheiterten Versuch (Nachtrag K4-107 verallgemeinert).
- Fehlerfälle mit sofortiger Wiederholung: keiner gefunden. `err-db-busy` (Sperre der Crawl-Datei) kommt erst nach dem
  `busy_timeout` von 5 s der Verbindung (`os-store/src/files.rs`), ist also keine kurz gehaltene Sperre; `err-cancelled`
  aus dem Lesepool tritt beim Schließen des Crawls auf, eine Wiederholung ist dort zwecklos. Beide nehmen den
  gedrosselten Weg.

## 2. Spec

`docs/spec/05-ui.md`, UI-018, Nachtrag 02.12.2026 (K4-107): wörtlich eingefügt (7be5260c), präzisiert („genau ein weiterer
Versuch nach der letzten Änderung, danach ausgesetzt“, c3abb54f) und verallgemeinert (jede gescheiterte Aktualisierung,
Regex-Schrittgrenze, b352594a) – jeweils nach Vorgabe des Orchestrators.

## 3. Änderung

`crates/os-app/src/views/mod.rs`, nur die Pflegeschleife (`start_worker`) und eine Hilfsstruktur daneben:

- `Throttle` je View (ausgesetzt, frühester nächster Versuch, Änderungszähler beim letzten gescheiterten Versuch) und
  ein Änderungszähler (`enqueue`).
- Gescheiterter Versuch (jeder Fehler): Der Stapel bleibt liegen (mit inzwischen eingetroffenen Änderungen
  zusammengeführt); nächster Versuch frühestens nach `throttle_pause` = max(2 s, 3 × Dauer des Versuchs, gemessen auf
  der Uhr der App). Weiter nur, solange seit Beginn des gescheiterten Versuchs Änderungen eingetroffen sind; sonst genau
  ein weiterer Versuch, scheitert auch er, ruht die Pflege bis zur nächsten Änderung (der Stapel bleibt erhalten).
- Protokoll: `warn` „Aktualisierung der Ansicht ausgesetzt“ (mit `code`, Fehler und View) einmal beim Eintritt, `info`
  „Aktualisierung der Ansicht fortgesetzt“ einmal beim nächsten erfolgreichen Versuch; keine Zeile je Versuch.
- Die Pause hält weder die View noch die App und zählt nicht als laufende Pflege (`settle` wartet nicht darauf). Sie
  endet sofort, wenn die View geschlossen (`TabView::closed`, aus `view.close`; auch wenn die View zur Wiederverwendung
  ruht) oder freigegeben wird (`Drop`); ohne View bzw. App endet die Schleife. Wiederverwendung (`rebind`) hebt das
  Schließen auf.
- Erfolgreiche Pflege und Ansichten ohne Fehler: unverändert (kein Warten; einziger Zusatz ist die Kopie des Stapels von
  höchstens `CHANGE_LIMIT` = 4096 IDs je Lauf, die ein Fehler wieder einreiht).
- Testschnittstelle `set_maintenance_hook_for_tests` (`#[doc(hidden)]`, ohne gesetzten Haken keine Wirkung): wird zu
  Beginn jedes Pflegelaufs mit der View-ID aufgerufen; `Some(error)` beendet den Lauf mit diesem Fehler.
- Unverändert: Suchfrist, `apply_changes`, Suche, Oberfläche. Die Lösung „Suche nur für geänderte URLs nachführen“ ist
  nicht Teil des Pakets.

## 4. Kriterien → Tests

`crates/os-app/tests/view_maintenance_throttle.rs` (Fehler über den Testhaken, Warnzeilen über einen eigenen
`tracing`-Subscriber; echte Pausen von 2 s, geprüft werden Zählungen und Abstände nach unten, Wartepunkte mit 30 s Frist):

| Kriterium (UI-018, Nachtrag K4-107) | Test |
|---|---|
| max(2 s, 3 × letzte Dauer) | `throttle_pause_is_the_larger_of_two_seconds_and_three_times_the_last_run` |
| Suche reißt die Frist bei laufenden Änderungen → höchstens ein Lauf je Drosselfenster, Warnung genau einmal (Code `Timeout`), keine Zeile je Versuch; danach aktueller Stand und Ende vermerkt | `a_search_missing_its_deadline_is_retried_throttled_with_one_warning` |
| Regex-Schrittgrenze (`err-view-query`) → derselbe Weg, Warnung mit Code `InvalidInput` | `a_regex_step_limit_is_throttled_the_same_way` |
| Änderungen hören auf → genau ein weiterer Lauf, danach Ruhe; neue Änderung → wieder ein Lauf (plus der eine weitere), danach Ruhe; Erfolg wendet den liegen gebliebenen Stapel an | `after_the_last_change_exactly_one_more_attempt_then_rest` |
| Schließen der Ansicht beendet die Pause sofort; `settle` wartet nicht auf die Pause | `closing_the_view_ends_the_throttle_pause` |
| Erfolgreiche Pflege unverändert (kein Warten, kein „ausgesetzt“) | `successful_maintenance_is_not_throttled` |

Beleg (Lauf 2): Mit dem `views/mod.rs` von `main` plus nur dem Testhaken sind fünf der sechs Tests rot (zwei Läufe
0,30 s auseinander; kein weiterer Versuch; ein Lauf nach dem Schließen). `successful_maintenance_is_not_throttled` war im
Beleg und in Lauf 2 mit der Änderung rot (eine von vier Änderungen kam im Test nicht an: Der Feed gibt Zeilen nur in
einem fälligen Poll weiter, der Test stellte die Uhr beim Warten nicht weiter); in Lauf 3 stellt der Test die Uhr beim
Warten weiter. In Lauf 3 war `after_the_last_change_exactly_one_more_attempt_then_rest` einmal von drei Läufen rot
(3 statt 2 Läufe): Die Testhilfe `insert` schreibt Zeile und `change_seq` in zwei Anweisungen, ein Poll dazwischen meldet
dieselbe URL zweimal. Der Test schreibt jetzt in einer Transaktion und lässt vor dem Haken noch gehaltene Änderungen des
Öffnens ankommen; Lauf 4: fünfmal grün.

## 5. Läufe

Mac mini, `heavy.lock`, Baum `wt/fix-ai-preview-stale` (rsync, geänderte `*.rs` per touch). Lauf 1 (06:44) vor dem Start
zurückgezogen (Ergänzung des Orchestrators zu Punkt 4). Hauptlauf mit `-- --skip zeitbudget::`; Logs unter
`/Volumes/osbuild/openspider/vmt-run{2,3,4}.log` und `vmt-r{2,3,4}-*.log`.

| Lauf | Schritt | Exit | Ergebnis |
|---|---|---|---|
| 2 (06:51:58–07:04:02, 51→47 GB frei) | `cargo fmt --all --check` | 1 | nur Umbrüche im neuen Test (übernommen) |
| 2 | Beleg: `view_maintenance_throttle` mit `views/mod.rs` von `main` + Testhaken | 101 | 5 rot, 1 grün (`throttle_pause`) |
| 2 | os-app (20 Ziele, s. u.) | 101 | 19 Ziele grün; im neuen Ziel 5 grün, `successful_maintenance_is_not_throttled` rot (Testhilfe, s. Abschnitt 4) |
| 2 | os-analyze (9 Ziele) | 0 | 97 passed |
| 2 | `scripts/ci/zeitbudget.sh -p os-app` | 0 | 21 Ziele, alle Budgets grün (u. a. `b4_lagfix2`, `cmd_view_session`) |
| 2 | `cargo clippy --locked -p os-app --all-targets -- -D warnings` | 0 | – |
| 3 (07:11:08–07:13:02, 103 GB frei) | fmt | 0 | – |
| 3 | `view_maintenance_throttle` ×3 | 101 / 0 / 0 | 1. Durchgang: Ruhe-Test 3 statt 2 Läufe (Testhilfe, s. o.) |
| 3 | clippy os-app | 0 | – |
| 4 (07:14:01–07:15:54, 103 GB frei) | fmt | 0 | – |
| 4 | `view_maintenance_throttle` ×5 | 0 / 0 / 0 / 0 / 0 | je 6 passed |
| 4 | clippy os-app | 0 | – |

Die übrigen Ziele aus Lauf 2 hängen nur an `views/mod.rs`, das seit Lauf 2 unverändert ist; seitdem geändert wurde nur
der neue Test.

os-app-Ziele: `ls crates/os-app/tests | grep -iE "view|feed|search"` (dazu das neue Ziel) und `grep -l "OUT-229"
crates/os-app/tests/*.rs`; os-analyze-Ziele: `ls crates/os-analyze/tests | grep -iE "search|views"`.

## 6. Fremde Dateien (K2-92)

| Datei | Grund |
|---|---|
| `crates/os-app/src/commands/view.rs` | `view.close` ruft `TabView::closed()` (vier Zeilen): Eine geschlossene View ruht bis zu 60 s zur Wiederverwendung und würde die Pause sonst nicht beenden |
| `docs/spec/05-ui.md` | Nachtrag K4-107 nach Vorgabe des Orchestrators |

PAKET FERTIG

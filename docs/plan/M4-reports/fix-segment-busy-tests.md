# fix-segment-busy – Unabhängige Abnahmetests (Bericht)

- **Paket:** Fix `fix-segment-busy` (01 CRAWL-134, Nachtrag 29.11.2026; 08 AI-020 [M4], Nachtrag 28.11.2026, Ergänzung (b))
- **Zweig:** `fix/segment-busy-tests`, Tests auf dem Lieferstand `26e2c1d3`; Vorher-Stand für die Gegenprobe:
  `main:crates/os-analyze/src/segments/mod.rs` und `main:crates/os-app/src/commands/segment.rs`.
- **Vorgehen:** Erwartungen nur aus `docs/spec/01-crawl.md` (CRAWL-134 samt Nachtrag 29.11.2026) und `docs/spec/08-ai.md`
  (AI-020, Nachtrag 28.11.2026, (b)). Bauer-Bericht und die beiden Bauer-Tests nicht gelesen. Produktcode nur zum
  Finden der Schnittstellen gelesen.
- **Läufe:** Mac mini, Baum `wt/ai-d03`, unter `heavy.lock`, `--locked`. Logs in `/Volumes/osbuild/openspider/`:
  `fix-segment-busy-tests-run1.log`, `-run2.log` (Lieferstand, Entwicklung), `-old1.log`, `-old2.log`, `-old3.log`,
  `-final-stale.log` (alter Stand), `-final.log` (Endstand: 3 Läufe aller neuen Tests, 10 Läufe `acceptance_n01_app`,
  fmt, Clippy).

## Neue Dateien

| Datei | Tests |
|---|---|
| `crates/os-analyze/tests/acceptance_fix_segment_busy.rs` | 7 (seit dem Nachtrag Linux-CI; vorher 6) |
| `crates/os-app/tests/acceptance_fix_segment_busy.rs` | 11 |
| `crates/os-app/tests/acceptance_fix_segment_busy_ai.rs` | 1 |
| `tests/fixtures/acceptance-fix-segment-busy/shop.sql` | Fixture: Nachbildung von `crawl-shop` (CRAWL-134, „Testfixture“): 62 interne URLs (Start, 40 `/produkt/` davon 3 × 404, 10 `/kategorie/`, 10 `/blog/`, `/fehler` mit 500), 2 externe |

Der KI-Test nutzt die vorhandene Fixture-Site `tests/fixtures/ai/site/` und den ai-mock (unverändert).

**Schreibsperre deterministisch:** Eine zweite Verbindung hält `BEGIN IMMEDIATE`. Die zuordnende Verbindung bekommt einen
Busy-Handler (über `sqlite3_busy_handler`, in os-app über `WriteQueue::submit_file` auf der Verbindung der
Schreibwarteschlange), der meldet, dass sie auf die Sperre wartet; erst daraufhin gibt die zweite Verbindung frei.
Scheitert die Zuordnung sofort, wird der Handler nie aufgerufen, und die Sperre fällt erst nach dem Ende des Aufrufs.
Keine Schlafzeit ist Beweis. „Über die Wartezeit hinaus“: echte Wartezeit der Verbindung auf 150 ms gesetzt, die zweite
Verbindung gibt erst nach dem Aufruf frei. Ausnahme KI-Test: siehe „Hinweise zur Testtechnik“.

**Abbruch deterministisch (os-analyze):** Ein Autorisierer (`sqlite3_set_authorizer`) bricht die Marke ab, sobald die
Zuordnung `INSERT INTO url_segments` vorbereitet – zu diesem Zeitpunkt hat sie in ihrer Transaktion die bisherige
Zuordnung bereits gelöscht.

## Ergebnisse

„Alt“ = Gegenprobe mit den beiden Produktdateien aus `main` im Mini-Baum (alle Tests kompilieren gegen den alten Stand;
keine neue öffentliche Funktion verwendet). Zahlen = Läufe mit diesem Ergebnis / Läufe der jeweiligen Testfassung.

| Test | Spec | Lieferstand | Alt |
|---|---|---|---|
| **os-analyze** `current_rules_are_used_after_a_change_in_the_crawl_file_and_stay_in_the_configuration` | CRAWL-134 Nachtrag (1), Krit. 1 | grün 4/4 | grün 4/4 – beweist nichts gegen den alten Stand (`refresh_current` gab es schon); Regressionsschutz |
| os-analyze `removed_rules_and_swapped_order_are_used_at_the_call` | CRAWL-134 Nachtrag (1); Krit. „Tausch der Reihenfolge“ | grün 4/4 | grün 4/4 – wie oben |
| os-analyze `assignment_waits_for_a_foreign_write_lock_released_within_the_wait_time` | CRAWL-134 Nachtrag (2), Krit. 3; „Summe … = interne URLs“ | grün 4/4 | **rot 4/4** („database is locked“, Handler nie aufgerufen) |
| os-analyze `refresh_with_the_current_rules_waits_for_a_foreign_write_lock` | CRAWL-134 Nachtrag (1)+(2) | grün 4/4 | **rot 4/4** |
| os-analyze `lock_held_beyond_the_wait_time_fails_and_keeps_the_previous_assignment` | CRAWL-134 Nachtrag (2), „erst nach Ablauf der Wartezeit … Fehler“ | grün 4/4 | grün 4/4 (alt scheitert sofort; erwartet, kein Regressionsbeweis) |
| os-analyze `cancellation_after_the_first_write_keeps_the_previous_assignment_complete` | CRAWL-134 (Auftrag Punkt 4) | grün 4/4 | grün 4/4 (erwartet) |
| os-analyze `cancellation_between_assignment_and_definitions_keeps_both_old_in_one_snapshot` (Nachtrag Linux-CI) | CRAWL-134 (Auftrag Punkt 4) | grün 1/1 | nicht gelaufen (der alte Stand schrieb ebenfalls in einer Transaktion) |
| **os-app** `reassign_right_after_a_rule_change_uses_the_new_rule_and_keeps_it` (`config.set`, mehrfacher Aufruf) | CRAWL-134 Nachtrag (1), Krit. 1 | grün 5/5 | rot 2/6 (Rennen mit der Live-Zuordnung der App, siehe unten) |
| os-app `reassign_right_after_a_change_in_the_crawl_file_uses_the_new_rule` | CRAWL-134 Nachtrag (1), Krit. 1 | grün 5/5 | **rot 6/6** (alte Regel zugeordnet) |
| os-app `sidebar_right_after_a_rule_change_counts_the_new_rule` (`config.set`, Wiederholung, Rückwechsel) | CRAWL-134 Nachtrag (1), Krit. 2 | grün 3/3 (Fassung mit „Blog“; frühere Fassung 2/2) | **rot 6/6** |
| os-app `sidebar_right_after_a_change_in_the_crawl_file_counts_the_new_rule` | CRAWL-134 Nachtrag (1), Krit. 2 | grün 3/3 | **rot 6/6** |
| os-app `swapped_order_and_removed_rules_are_used_at_the_call` | CRAWL-134 Nachtrag (1); Krit. „Tausch der Reihenfolge“; leere Liste | grün 5/5 | **rot 6/6** |
| os-app `reassign_waits_for_a_foreign_write_lock_released_within_the_wait_time` | CRAWL-134 Nachtrag (2), Krit. 3 | grün 4/4 | **rot 6/6** |
| os-app `segment_save_waits_for_a_foreign_write_lock_released_within_the_wait_time` | CRAWL-134 Nachtrag (2), Krit. 3 | grün 4/4 | **rot 6/6** |
| os-app `sidebar_waits_for_a_foreign_write_lock_and_counts_the_new_rule` | CRAWL-134 Nachtrag (1)+(2) | grün 5/5 | rot 3/6 (Rennen mit der Live-Zuordnung) |
| os-app `lock_held_beyond_the_wait_time_reports_an_error_and_keeps_the_previous_assignment` (`segment.save`) | CRAWL-134 Nachtrag (2) | grün 4/4 | grün 6/6 (erwartet) |
| os-app `read_only_crawl_file_shows_the_stored_assignment_without_writing` | CRAWL-134 Nachtrag (3) | grün 5/5 | grün 6/6 (erwartet: der alte Stand schrieb hier auch nicht) |
| os-app `cancelled_sidebar_and_reassign_leave_a_complete_assignment` | CRAWL-134 (Auftrag Punkt 4) | grün 5/5 | grün 6/6 (erwartet) |
| **os-app KI** `estimate_under_a_foreign_write_lock_waits_and_uses_the_current_rule_like_the_run` | AI-020 [M4] (b); CRAWL-134 Nachtrag (1)+(2) | grün 4/5 (Lauf 1 rot: Testtechnik, siehe unten; danach 4/4 grün) | **rot 4/4** („database is locked“ – das CI-Symptom) |

Endstand (`-final.log`): 3 × (6 + 11 + 1) Tests grün, `cargo fmt --all --check` grün,
`cargo clippy -p os-analyze -p os-app --all-targets --locked -- -D warnings` grün.

**Punkt 5 – `acceptance_n01_app` 10-mal:** 10/10 grün (je 11 Tests), darunter
`e19_b_stale_assignment_is_refreshed_before_estimate_and_run` und
`e19_segment_question_has_no_entries_during_the_crawl_and_runs_after_it` je 10/10 `ok`. Hinweis: Im versehentlich auf dem
alten Stand gelaufenen Durchgang (`-final-stale.log`, siehe unten) waren beide in mindestens 2 Läufen ebenfalls grün –
die Wiederholung von N01 allein zeigt den Fehler also nicht zuverlässig; das bestätigt, dass er vom Zeitverhalten
abhängt (fremder Schreiber zur rechten Zeit).

## Befunde

Keine. Gegen den Lieferstand ist kein Test rot, der aus der Spec folgt.

## Hinweise zur Testtechnik und Beobachtungen

1. **Live-Zuordnung der App (`segment::on_startup`, Takt 250 ms) verdeckt den alten Fehler zeitabhängig.** Nach einer
   Regeländerung ordnet sie mit der Regel der Datei neu zu; gewinnt sie das Rennen gegen den Command, war der alte Stand
   „zufällig richtig“. Daher sind zwei Tests gegen den alten Stand nur teilweise rot (2/6, 3/6). Für jeden Punkt gibt es
   aber einen Test, der gegen den alten Stand in allen Läufen rot war: Kriterium 1 (`reassign_right_after_a_change_in_the_crawl_file…`),
   Kriterium 2 (beide Seitenleisten-Tests: das Segment heißt nach der Änderung „Blog“, so fällt auch die Mischung alter
   Namen mit einer inzwischen erneuerten Zuordnung auf), Kriterium 3 (`segment_save_waits…`, `reassign_waits…`, os-analyze).
   In den Sperr-Tests ändert die zweite Verbindung die Regel unmittelbar vor `BEGIN IMMEDIATE`, damit die Live-Zuordnung
   kein Zeitfenster vor der Sperre hat.
2. **Ob der Command selbst oder die Live-Zuordnung gewartet hat**, ist in os-app nicht unterscheidbar (gleiche
   Schreibwarteschlange). Der eindeutige Nachweis „wartet statt sofort zu scheitern“ steht in os-analyze und im
   `segment.save`-Test (dort hat die Live-Zuordnung nichts zu tun).
3. **KI-Test ohne eigenen Busy-Handler:** Im ersten Lauf scheiterte der Voranschlag auch auf dem Lieferstand mit
   „database is locked“. Ursache war meine Testtechnik: `os_store::view_cache::save` liest `PRAGMA busy_timeout`, setzt 0
   und stellt den gelesenen Wert wieder her; ein per `sqlite3_busy_handler` gesetzter Handler meldet dort 0 und ist danach
   entfernt (nach einem Crawl speichert die App View-Caches). Für das Produkt ohne Belang (es nutzt `busy_timeout`, der
   Wert wird korrekt wiederhergestellt). Der KI-Test hält die Sperre daher mit der echten Wartezeit der App (5 s):
   Freigabe nach 1,5 s oder bei Rückkehr des Commands; geprüft wird „kein Fehler“ und „Rückkehr nicht vor der Freigabe“
   (die Zuordnung war zum Aufruf veraltet). Die 1,5 s sind Haltezeit, kein Beweis; alt scheitert der Aufruf sofort.
4. **Gegenprobe und cargo-Zeitstempel:** `rsync -a` stellt die Lieferdateien mit ihrem älteren mtime wieder her; cargo hielt
   den mit den alten Dateien gebauten Stand dann für aktuell. Der erste Endlauf lief deshalb noch gegen den alten Stand
   (`-final-stale.log`, als weitere Gegenprobe gewertet: 3 Durchgänge). Danach beide Produktdateien per `touch` neu
   markiert, Neubau von os-analyze/os-app im Log sichtbar, Endlauf wiederholt (`-final.log`). Die Läufe `-old2`/`-old3`
   liefen korrekt auf dem alten Stand (alte Dateien per `scp` mit neuem mtime eingespielt). Der Mini-Baum steht wieder auf
   dem Lieferstand.

## Unklarheiten der Spec

1. **Wartezeit:** Der Nachtrag nennt „die Wartezeit der Verbindung“ ohne Wert. Getestet: Freigabe innerhalb der Wartezeit
   → Erfolg; Sperre über eine (im Test auf 150 ms gesetzte) Wartezeit hinaus → Fehler. Der Wert in der App (5 s) ist nicht
   spezifiziert.
2. **Leere Segmentliste in der Seitenleiste:** Ob dann eine Zeile „Kein Segment“ (= alle internen URLs) erscheint oder
   gar keine Zeile, sagt die Spec nicht. Der Test akzeptiert beides, verlangt aber, dass kein Zähler eines entfernten
   Segments erscheint.
3. **Abbruch:** Die Spec sagt zum Abbruch der Seitenleiste bzw. von „Segmente neu zuordnen“ nichts Ausdrückliches; geprüft
   nach Auftrag (alte oder neue Zuordnung vollständig, Definitionen passend, Konfiguration mit der neuen Regel).
4. **Fremd geschriebene URL ohne Änderungsfeed:** Dass eine Zuordnung, die nach der Freigabe beginnt, eine in der fremden
   Transaktion angelegte URL mit erfasst, folgt aus „vollständig“; die Spec sagt nicht, ob das auch ohne Erhöhung von
   `change_seq` gelten muss. Die Tests erwarten es (os-analyze, os-app `reassign_waits…`, `segment_save_waits…`).
   **Entschieden (Orchestrator, 30.11.2026):** Eine URL ohne Änderungsfeed ist kein Produktfall (URLs schreibt nur die
   Engine, und sie erhöht `change_seq`); die Spec braucht dazu keine Aussage. Die Tests sind umgestellt, siehe
   „Nachtrag zur zweiten Runde (30.11.)“.

## Nicht geprüft

- Zuordnung **während** des Crawls (Live-Zuordnung ≤ 1 s) unter einer fremden Sperre; die Crawl-Analyse als echter
  Sperrhalter (simuliert durch eine zweite Verbindung).
- KI-Lauf (`ai.decisionsRun`) **unter** der Sperre; geprüft nur der Voranschlag unter der Sperre und der Lauf danach
  (gleiche Zuordnung, gleiche Zahl).
- Abbruch mitten im Schreiben über die Commands (in os-app nur bereits abgebrochene Marke bzw. sofortiges `op.cancel`;
  der deterministische Abbruch nach dem ersten Schreibschritt nur in os-analyze).
- Nur lesend geöffnete Datei über Dateirechte des Betriebssystems (geprüft mit nur lesender Sitzung; Datei und `-wal`
  byte-gleich).

## Gelesene fremde Dateien

| Datei | Zweck |
|---|---|
| `CLAUDE.md`, `docs/spec/01-crawl.md` (CRAWL-134), `docs/spec/08-ai.md` (AI-020 mit Nachträgen) | Regeln, Erwartungen |
| `crates/os-analyze/src/segments/mod.rs`, `stats.rs`, `live.rs`, `rules.rs` (Anfang) | Schnittstelle `segments`, Feldnamen |
| `crates/os-app/src/commands/segment.rs`, `config.rs` (`config.set`), `ai_run.rs` (`plan_new_run`) | Commands, Ablauf |
| `crates/os-app/src/write_queue.rs` (`submit_file`, `BUSY_TIMEOUT`), `runtime/mod.rs` (`CallCtx`), `runtime/sessions.rs`, `ops.rs` (Signaturen), `dto/sidebar.rs` (`SegmentRow`), `lib.rs`, `clippy.toml`, `Cargo.toml` | Schnittstellen, Lints |
| `crates/os-store/src/open.rs`, `writer.rs` (Busy-Handler), `view_cache.rs` (`save`), `migrations/0001_init.sql` (`urls`), `0003_m2.sql` (`url_segments`) | Verbindungen, Schema |
| `crates/os-model/src/enums_m2.rs` (`SegmentOp`) | Operatoren |
| rusqlite 0.41.1 `src/busy.rs`, `src/lib.rs` (`handle`), libsqlite3-sys-Bindings | FFI-Signaturen |
| `crates/os-analyze/tests/framework_common.rs` (benutzt), `segments_rules.rs` (Anfang) | Technik: Crawl-Datei anlegen |
| `crates/os-app/tests/runtime_common.rs` (benutzt), `acceptance_d05_support/mod.rs` (benutzt), `ai_run_support.rs`, `cmd_segment_commands.rs`, `acceptance_n01_app.rs` (Hilfen und Aufbau von `e19_b`) | Technik: App, Sitzung, KI-Crawl, `config.set` |
| `tests/fixtures/out-m2-export/crawl.sql` (Anfang) | Form einer SQL-Fixture |
| `git diff main --stat`, Diff der beiden Produktdateien, Commit-Betreffs des Zweigs | Lieferumfang, Vorher-Stand |

Nicht gelesen: `docs/plan/M4-reports/fix-segment-busy.md`, `crates/os-analyze/tests/fix_segment_busy.rs`,
`crates/os-app/tests/segment_current_rule.rs`. Bei einer `grep`-Suche nach `unsafe` über alle Testdateien erschien eine
Zeile aus `fix_segment_busy.rs` (`let rc = unsafe {`); sonst nichts daraus.

## Nachtrag Linux-CI (29.11.2026)

**Anlass:** `cancelled_sidebar_and_reassign_leave_a_complete_assignment` war in der GitHub-CI (Job linux-core, Zweig
`int/fix-segment-busy`) rot, `acceptance_fix_segment_busy.rs:785` in `assert_old_or_new`: gespeicherte Zuordnung = alte
Regel (40 × `/produkt/`), gespeicherte Definitionen = schon die neue Regel `/blog/`.

**Ergebnis: Testrennen, kein Befund.**

*Beleg aus dem Lieferstand* (`crates/os-analyze/src/segments/mod.rs`): Jede Zuordnung schreibt Zuordnung und Definitionen
in einer Transaktion. `assign` beginnt sie in Zeile 117 (`AssignmentTransaction::start`, ohne laufende Transaktion
`BEGIN IMMEDIATE`, Zeile 256). In ihr stehen das Löschen (Zeile 122/125) und Einfügen (Zeile 130) in `url_segments`,
dann `segments.definitions` (Zeile 140–143), die Konfiguration (Zeile 144–148) und die Folgezähler. Festgeschrieben
wird in Zeile 162. Jeder Abbruch (Zeile 134, 160) und jeder Fehler endet ohne `commit`; `Drop` rollt zurück
(Zeile 274–283). `save` (Zeile 299–303) umschließt dasselbe mit einer eigenen Transaktion. Andere Schreiber von
`url_segments` oder `segments.definitions` gibt es in `crates/*/src` nicht (`grep`).

*Deterministische Nachstellung des Abbruchs zwischen den beiden Schreibschritten* (neuer Test
`cancellation_between_assignment_and_definitions_keeps_both_old_in_one_snapshot`, os-analyze): Ein Autorisierer bricht
ab, nachdem die Zuordnung `INSERT INTO url_segments` vorbereitet hat und sobald sie das erste `INSERT INTO crawl_meta`
vorbereitet (das Schreiben von `segments.definitions`). Danach zeigt eine Lesetransaktion die alte Zuordnung *und* die
alten Definitionen. Ergebnis: grün.

*Ursache des roten Laufs:* `assert_old_or_new` las Zuordnung und Definitionen in getrennten Lesezugriffen: `stored()`
liest erst `saved_config`, dann `url_segments`, jeweils ein eigener Schnappschuss; danach liest es `saved_config` noch
einmal über eine zweite Verbindung. Die automatische Zuordnung der App (`segment::on_startup`, Takt 250 ms) ordnet in
diesem Test nach der Regeländerung mit `/blog/` neu zu. Schreibt sie zwischen diesen Zugriffen, sieht der Test die alte
Zuordnung und die neuen Definitionen, obwohl die Datei zu jedem Zeitpunkt stimmig war.

*Nachstellung auf dem Mini* (Log `fix-segment-busy-tests-linux1.log`, Lieferstand, alte Testfassung): Der Test allein
lief 30/30 grün. Die ganze Datei unter `nice -n 19` mit `--test-threads=8` (Last durch die parallelen Tests; `nice` wie
in `.github/workflows/release.yml`, nichts installiert) lief 28/30 grün, 2 × rot mit genau derselben Meldung
(`:785`, alte Zuordnung, neue Definitionen).

**Geändert (nur Tests):**
- `crates/os-app/tests/acceptance_fix_segment_busy.rs`: neue Hilfe `snapshot` (eine Lesetransaktion `BEGIN DEFERRED` …
  `ROLLBACK`). `stored()` liest jetzt in einem Schnappschuss. `assert_old_or_new` liest Zuordnung, Definitionen,
  Erwartungsmenge und Konfiguration in *einem* Schnappschuss und verlangt weiterhin, dass die Zuordnung vollständig zu den
  Definitionen desselben Stands passt. Das ist keine Lockerung: Ein halber Schreibvorgang wäre auch im Schnappschuss
  sichtbar.
- `crates/os-app/tests/acceptance_fix_segment_busy_ai.rs`: `in_segment` liest Definitionen und Zuordnung in einer
  Lesetransaktion.
- `crates/os-analyze/tests/acceptance_fix_segment_busy.rs`: der Abbruchpunkt im Autorisierer ist jetzt wählbar, dazu der
  neue Test oben.
- *Gleiche Schwäche in den anderen Tests geprüft:* Die os-analyze-Tests haben keinen gleichzeitigen Schreiber.
  `assert_consistent` (os-app) zählt mit einer einzigen Abfrage, und `internal_count` ändert sich nicht. Die übrigen
  Vergleiche betreffen eine Regel, die sich zwischen den Lesezugriffen nicht mehr ändert. Alle laufen jetzt ohnehin über
  den Schnappschuss in `stored()`.

**Zahlen nach der Änderung** (Log `fix-segment-busy-tests-linux2.log`, Lieferstand):
- os-analyze 7/7 grün, darunter der neue Test.
- `cancelled_sidebar…` allein 30/30 grün.
- Ganze os-app-Datei unter `nice -n 19 --test-threads=8` 60/60 grün; vorher 28/30.
- KI-Test 3/3 grün.
- `cargo fmt --all --check` und `cargo clippy -p os-analyze -p os-app --all-targets --locked -- -D warnings` grün.

**Beobachtung am Produkt (kein Befund dieses Fixes, zur Einordnung):** `sidebar.segments` liest die Statistik über
`ReadPool::run_with` (`crates/os-app/src/pool.rs` Zeile 286–317, ohne `BEGIN`; anders als `run_snapshot`, Zeile 224 ff.
mit `BEGIN DEFERRED`, Zeile 255). `segments::statistics` besteht aus mehreren Anweisungen
(`crates/os-analyze/src/segments/stats.rs`), jede mit eigenem Schnappschuss. Schreibt eine gleichzeitige Zuordnung
dazwischen, kann die Seitenleiste Zähler aus zwei Ständen mischen. Das CRAWL-134-Kriterium „Summe der Segmentzähler +
‚Kein Segment‘ = Anzahl interner URLs“ wäre dann für diesen einen Aufruf verletzt. Dazu passt die Gegenprobe oben: Auf dem
alten Stand zeigten die Seitenleisten-Tests ohne Namenswechsel die alten Namen mit der inzwischen erneuerten Zuordnung.
Nicht deterministisch nachgestellt; ein Test dafür bräuchte einen Eingriff zwischen zwei Anweisungen auf der Verbindung
des Lese-Pools. Empfehlung an den Orchestrator: entscheiden, ob `sidebar.segments` `run_snapshot` verwenden soll.


## Zweite Runde (30.11.)

- **Lieferstand:** `int/fix-segment-busy-2` (`e556bc18`, `main` plus Nacharbeit). Zweig `fix/segment-busy-tests-2`.
  Vorher-Stand der Gegenprobe: `9312ae5a` für `crates/os-analyze/src/segments/{live,mod}.rs`,
  `crates/os-app/src/commands/segment.rs` und `crates/os-cli/src/exec.rs`; nur im Mini-Baum `wt/ai-s02` eingespielt,
  danach Lieferstand per rsync zurück und `touch`.
- **Erwartung:** Auftrag des Orchestrators (Auslegung von CRAWL-134, Nachtrag 29.11.2026, Regeln (1) und (2)).
  Schreibt eine zweite Verbindung, während eine Zuordnung an der Schreibsperre wartet, eine neue Regel fest, gilt:
  Die Zuordnung verwendet die neue Regel. Die Konfiguration enthält danach die neue Regel. Zuordnung, Definitionen und
  Konfiguration sind in einem Schnappschuss stimmig.
- **Nicht gelesen:** Abschnitt „Nacharbeit 2“ des Bauer-Berichts und `crates/os-analyze/tests/fix_segment_busy_rules.rs`.

### Technik

Die zweite Verbindung hält `BEGIN IMMEDIATE` und schreibt darin die neue Regel. Der Busy-Handler des Wartenden meldet
das Warten und versucht die Sperre erst wieder, wenn die zweite Verbindung *alle* Schreibschritte festgeschrieben hat.
So steht der Wartende auch zwischen zwei Festschreibungen sicher an (A → B → C). In os-app sitzt der Handler auf der
Verbindung der Schreibwarteschlange. Im KI-Test wird er erst gesetzt, nachdem die Zuordnung nach dem Crawl zur Ruhe
gekommen ist und die Schreibwarteschlange abgearbeitet hat (View-Cache-Hinweis, erste Runde).

Zeitgesteuert, weil der Wartende eine eigene, für den Test unerreichbare Verbindung hat (die Haltezeit ist kein Beweis,
geprüft wird das Ergebnis):
- die headless Live-Zuordnung `os_analyze::segments::observe`: Sperre 1,5 s;
- die Kommandozeile (eigener Prozess): Sperre 1,5 s.

Gemeinsame Hilfen liegen in `crates/os-analyze/tests/acceptance_fix_segment_busy_rules_support/mod.rs`; os-app bindet
sie per `#[path]` ein.

### Neue Tests (18, dazu 3 Messungen mit `#[ignore]`)

| Datei | Tests |
|---|---|
| `crates/os-analyze/tests/acceptance_fix_segment_busy_rules.rs` | 6 + 1 Messung |
| `crates/os-analyze/tests/acceptance_fix_segment_busy_rules_current.rs` | 3 (die neuen Funktionen) |
| `crates/os-app/tests/acceptance_fix_segment_busy_rules.rs` | 6 + 1 Messung |
| `crates/os-app/tests/acceptance_fix_segment_busy_rules_ai.rs` | 2 + 1 Messung |
| `crates/os-cli/tests/acceptance_fix_segment_busy_rules_cli.rs` | 1 (os-cli statt der beiden genannten Ordner, weil `--load-crawl` dort getestet wird) |

### Ergebnisse

„Liefer“ = grüne Läufe / Läufe auf dem Lieferstand (`fix-segment-busy-tests2-run1/-run2/-final/-final2.log`). „Alt“ =
rote Läufe / Läufe gegen `9312ae5a` (`-old1/-old2/-old3.log`).

| Weg / Test | Spec | Liefer | Alt |
|---|---|---|---|
| `os_analyze::segments::refresh_current`, Zuordnung zum Aufruf aktuell (`…fresh_at_call`) | CRAWL-134 Nachtr. (1)+(2) | 21/21 | **rot 3/3** (prüft „veraltet“ vor der Sperre: tut nichts; Regel neu, Zuordnung alt) |
| dto., zum Aufruf veraltet, B festgeschrieben, C während des Wartens (`…stale_at_call`) | dto. | 21/21 | **rot 3/3** (B zugeordnet und über C zurückgeschrieben) |
| dto., Regel während des Wartens entfernt | dto. | 21/21 | **rot 3/3** |
| dto., A → B → C während des Wartens | dto. | 21/21 | **rot 3/3** |
| headless Live-Zuordnung `observe` (zeitgesteuert) | dto. | 21/21 | **rot 3/3** |
| `segments::save` mit der Regel des Nutzers, während eine andere festgeschrieben wird | CRAWL-134 (Stimmigkeit) | 21/21 | grün 3/3 (erwartet; siehe Unklarheit 1) |
| `reassign_current`, `reassign_current_if_stale`, `reassign_urls_current` | CRAWL-134 Nachtr. (1)+(2) | je 21/21 | kompiliert nicht (Funktionen neu) |
| `segment.reassign` | dto. | 21/21 | **rot 3/3** |
| `segment.reassign`, Regel entfernt | dto. | 21/21 | rot 2/3 (die Live-Zuordnung der App holt die Lage manchmal vor der Prüfung nach) |
| `segment.reassign`, A → B → C | dto. | 21/21 | rot 1/3 (ebenso) |
| `sidebar.segments`, zum Aufruf veraltet (B), C während des Wartens | dto. | 21/21 | **rot 3/3** |
| Live-Zuordnung der App (`segment::on_startup`) | dto. | 20/20 (Fassung mit Wiederholung; die erste Fassung 20/21, siehe unten) | **rot 6/6** (B über C zurückgeschrieben) |
| `segment.save`, während eine andere Regel festgeschrieben wird | CRAWL-134 (Stimmigkeit) | 21/21 | grün 3/3 (erwartet) |
| `ai.costEstimate` | AI-020 [M4] (b); CRAWL-134 Nachtr. (1)+(2) | 23/23 (Lauf 1 rot: Testtechnik, siehe unten) | rot 3/3 – Ursache dort: die alte Zuordnung wartet nicht, der KI-Laufrahmen scheitert danach an der weiter gehaltenen Sperre (`err-ai-run`, „database is locked“); die Regelprüfung wird nicht erreicht |
| `ai.decisionsRun` | dto. | 23/23 | rot 3/3, Ursache wie beim Voranschlag |
| `--load-crawl` mit Export auf das Segment (zeitgesteuert) | CRAWL-134 Nachtr. (1)+(2) | 21/21 | grün 3/3 – **beweist nichts gegen alt**: Der Prozess wartet schon beim Öffnen der Datei (Schreibzugriff beim Öffnen) und liest die Regel erst danach |

**Regression (Punkt 3):** Die drei Dateien der ersten Runde (os-analyze 7, os-app 11, os-app KI 1 Test) und die neuen
Dateien liefen 20-mal. Davon war der 20. Lauf unter Last (`nice -n 19`, `--test-threads=8`).
- Erste Runde: 19 von 20 Läufen grün. Einmal rot: `reassign_waits_for_a_foreign_write_lock_released_within_the_wait_time`
  (os-app, Lauf 4). Danach lief dieser Test allein 30/30 grün, zusammen also 1 rot in 50.
- Neue Dateien: alles grün bis auf einen Fehlschlag der ersten Fassung von `live_assignment_…` (siehe unten).
- `cargo fmt --all --check` und `cargo clippy -p os-analyze -p os-app -p os-cli --all-targets --locked -- -D warnings`
  sind grün.

### Befunde

Keine. Auf dem Lieferstand ist kein Test rot, der aus der Spec bzw. aus der Auslegung des Orchestrators folgt.

### Punkt 4 – Sperre auch, wenn nichts zu tun ist (Messungen, `--ignored --nocapture`)

Fremde Verbindung hält die Sperre länger als die Wartezeit; die Zuordnung ist zum Aufruf aktuell.

| Aufruf | Lieferstand | `9312ae5a` |
|---|---|---|
| `segments::refresh_current` (os-analyze, Wartezeit 150 ms) | **Fehler** „database is locked“ nach 217 ms | Ok nach 3 ms |
| `sidebar.segments` (Sperre 8 s) | Ok nach 575 ms | Ok nach 577 ms |
| `ai.costEstimate`, Frage **ohne** Segment-Bereich (Sperre 8 s) | Fehler nach 5,45 s (`err-ai-run`) | Fehler nach 5,48 s (`err-ai-run`) |
| `ai.costEstimate`, Frage **mit** Segment-Bereich (Sperre 8 s) | Fehler nach 5,41 s (`err-segment`) | Fehler nach 5,46 s (`err-ai-run`) |

- **Was sich ändert:** `refresh_current` nimmt die Sperre jetzt auch dann, wenn nichts zu tun ist, und scheitert an einer
  länger gehaltenen fremden Sperre. Vorher antwortete es sofort.
- **Ohne Folge für die Seitenleiste:** Sie ordnet nur bei geänderten Regeln zu.
- **Ohne Folge für den Voranschlag:** Er braucht auch ohne Segmentfragen einen Schreibzugriff und scheiterte schon
  vorher genauso nach der Wartezeit; es ändert sich nur die Stelle des Fehlers. Ein reiner Leseaufruf, der vorher sofort
  antwortete und jetzt scheitert, wurde über die Commands nicht gefunden.
- **Direkt betroffen** sind Aufrufer von `refresh_current`, die keinen anderen Schreibzugriff haben:
  - `--load-crawl` (Export): Der Prozess öffnet die Datei aber ohnehin schreibend und wartet dabei schon auf die Sperre.
  - die Live-Zuordnung: Sie ruft es nur, wenn sie etwas zu tun hat.
- **Spec:** Der Nachtrag (2) sagt „wartet die Zuordnung auf die Sperre …; erst nach Ablauf der Wartezeit … Fehler“, aber
  nicht, ob eine Prüfung ohne Zuordnung eine „Zuordnung“ ist. Daher **Unklarheit, kein Befund** (Unklarheit 3).

### Hinweise zur Testtechnik

1. **KI-Tests, erster Lauf rot:** Der Ausgangszustand wurde direkt nach dem Crawl geprüft, als die Live-Zuordnung noch
   nicht fertig war (Zuordnung leer). Der Busy-Handler war danach vom Speichern der View-Caches zurückgesetzt
   („database is locked“ sofort). Abhilfe: warten, bis die Zuordnung 600 ms stimmig ist, und die Schreibwarteschlange
   abarbeiten lassen, bevor der Handler gesetzt wird. Danach 23/23 grün.
2. **`live_assignment_…` (os-app), erste Fassung:** In 1 von 21 Läufen hat die Live-Zuordnung nicht gewartet. Sie hatte
   B wohl schon vor der Sperre zugeordnet; die Lage war damit nicht nachgestellt, das Endergebnis C war trotzdem richtig.
   Jetzt bis zu drei frische Versuche: mindestens einer muss gewartet haben, jeder muss mit C enden. In 20 Läufen war nie
   ein zweiter Versuch nötig; gegen alt rot 3/3.
3. **Erste Runde, `reassign_waits_…` (os-app) einmal rot (1 von 50):**
   - *Was gemessen wurde:* Die Zuordnung enthielt die 10 Blogseiten, nicht die in der fremden Transaktion angelegte
     11. Seite.
   - *Nicht gemessen, nur wahrscheinlich:* Die Live-Zuordnung hat nach der Regeländerung und vor der Sperre zugeordnet.
     Die neue URL ändert den Änderungsfeed nicht (`change_seq`), daher gilt die Zuordnung danach als aktuell.
   - *Bezug zur Spec:* Die Erwartung „11“ stützt sich auf Unklarheit 4 der ersten Runde, nicht auf eine Spec-Aussage.
   - *Datei nicht geändert* (Auftrag: bestehende Dateien nicht ändern). Vorschlag: In diesem Test die Regel in der
     Sperre ändern wie in der zweiten Runde, oder 10 und 11 zulassen.
4. Die Messungen tragen `#[ignore]`, weil sie keine Spec-Erwartung prüfen; sie laufen mit `--ignored --nocapture`.

### Unklarheiten der Spec

1. **Zwei Speicherungen treffen zusammen** (`segment.save` gegen eine andere festgeschriebene Regel): Die Spec sagt nicht,
   welche gilt. Lieferung und alter Stand lassen die zuletzt festgeschriebene gelten, hier die des Nutzers.
   Konfiguration, Definitionen und Zuordnung sind stimmig. Die Regel der anderen Verbindung geht ohne Hinweis verloren.
2. **„zum Aufruf gespeicherte Regel“ bei einem wartenden Aufruf:** Ist die Regel beim Aufruf gemeint oder beim Erhalt der
   Sperre? Getestet nach der Auslegung des Orchestrators: beim Erhalt der Sperre.
3. **Prüfung „veraltet“ unter einer fremden Sperre** (Punkt 4 oben).

### Nicht geprüft

- `--load-crawl` deterministisch gegen alt (siehe Tabelle).
- Die Zuordnung während eines laufenden Crawls mit gleichzeitiger Regeländerung über `config.set`.
- `ai.decisionsRun` mit Fragen ohne Segment-Bereich unter Sperre.

### Gelesene fremde Dateien (zusätzlich zur ersten Runde)

| Datei | Zweck |
|---|---|
| Diff `9312ae5a..e556bc18` der Produktdateien `crates/os-analyze/src/segments/{live,mod}.rs`, `crates/os-app/src/commands/segment.rs`, `crates/os-cli/src/exec.rs` (und `ai_suggest.rs` aus dem `main`-Merge) | Schnittstellen, Gegenprobe |
| `crates/os-app/src/commands/ai_run.rs` (`estimate`), `crates/os-app/src/pool.rs` (`run_with`) | Messung Punkt 4 |
| `crates/os-cli/tests/common/mod.rs`, `crates/os-cli/tests/segment_load.rs`, `crates/os-cli/Cargo.toml` | Technik `--load-crawl` |
| Commit-Betreffs des Zweigs `int/fix-segment-busy-2` | Lieferumfang |

## Nachtrag zur zweiten Runde (30.11.): fremd angelegte URL entfernt

**Entscheidung des Orchestrators (30.11.2026):** Unklarheit 4 der ersten Runde ist entschieden. Eine URL ohne
Änderungsfeed ist kein Produktfall: URLs schreibt nur die Engine, und sie erhöht `change_seq`. Die Spec braucht dazu
keine Aussage. Der Ausreißer `reassign_waits_…` (1 von 50) beruhte auf genau diesem Ablauf.

**Umgestellt:**
- *Fremde URL war Grundlage der Erwartung, jetzt Regeländerung in der Sperre:*
  - os-analyze `assignment_waits_…`: Die zweite Verbindung ändert in der gehaltenen Sperre die Regel `/produkt/` →
    `/blog/`. Der Wartende ist `refresh_current`. Geprüft werden das Warten und die neue Regel in einem Schnappschuss
    (Konfiguration, Definitionen, Zuordnung).
  - os-app `reassign_waits_…`: Die zweite Verbindung ändert die Regel jetzt *in* der Sperre statt davor. Geprüft wird
    die neue Regel in einem Schnappschuss (Hilfe `assert_new_rule_in_one_snapshot`).
- *Fremde URL war für die Erwartung unnötig, jetzt nur ein Metadaten-Schreibvorgang:*
  - os-app `segment_save_waits_…` (gespeichert wird die Regel des Nutzers): geprüft wird die Regel in einem Schnappschuss.
  - os-analyze und os-app `lock_held_beyond_the_wait_time_…`.
- Die Konstante `NEW_BLOG_URL` ist aus beiden Dateien entfernt. Keine Toleranz „10 oder 11“.

**Zahlen** (Log `fix-segment-busy-tests3.log`, Lieferstand `e556bc18`):
- Beide geänderten Dateien (`crates/os-analyze/tests/acceptance_fix_segment_busy.rs`, 7 Tests;
  `crates/os-app/tests/acceptance_fix_segment_busy.rs`, 11 Tests) liefen je 50-mal, davon 20 unter Last
  (`nice -n 19`, `--test-threads=8`): **100/100 Läufe grün**.
- `cargo fmt --all --check` und `cargo clippy -p os-analyze -p os-app --all-targets --locked -- -D warnings` grün.

**Gegenprobe gegen `9312ae5a`** (je 3 Läufe; danach Lieferstand wiederhergestellt und per `touch` markiert):

| Test | gegen `9312ae5a` |
|---|---|
| os-analyze `assignment_waits_…` | **rot 3/3** (wartet nicht: die Prüfung „veraltet“ vor der Sperre findet nichts zu tun) |
| os-app `reassign_waits_…` | **rot 3/3** (Definitionen bleiben `/produkt/`) |
| os-app `segment_save_waits_…` | grün 3/3 – erwartet: prüft Regel (2), die dort schon galt; gegen den Stand vor dem ersten Fix in dieser Fassung nicht erneut gelaufen |
| os-analyze und os-app `lock_held_beyond_the_wait_time_…` | grün 3/3 – erwartet (Fehler nach Ablauf der Wartezeit, auch alt) |

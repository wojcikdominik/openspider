# fix-lifecycle-crash-test – Wiederholungsprüfung nach K-49 statt Threads + 200 (CRAWL-125, PERF-005)

Zweig `fix/lifecycle-crash-test` (Basis `main` = `b5d49224`), Worktree `openspider-wt/fix-lifecycle-crash-test`, kein
Push. Bauer: Claude Opus 5.5. Nur Testcode und Test-Hilfsprogramm, kein Produktivcode, keine Manifest-/Lockfile-
Änderung. Alle Läufe auf dem Mac mini (Baum `wt/fix-ai-preview-stale`, unter `heavy.lock`, Logs
`/Volumes/osbuild/openspider/fix-lifecycle-crash-*.log`).

## Ausgangslage

`a_killed_crawl_is_incomplete_and_consistent_and_resumes_to_the_reference_result` war in der GitHub-CI (Linux)
wiederholt rot: „209 (212) wiederholte Abrufe (Grenze 204)“. Die Grenze `THREADS + 200` ist die alte Planzahl, die
K-49 abgeschafft hat. Das Produkt ist in Ordnung, wie die Nachstellung zeigt
(`/Volumes/osbuild/openspider/lifecycle-crash-diag.log`). Der Test prüfte eine falsche Zahl und die eigentliche
Zusage von CRAWL-125 gar nicht.

## Was der Test jetzt prüft

`crates/os-engine/tests/lifecycle_crash.rs`, Hilfsfunktion `check_repeats` (für beide Absturztests). Eingaben:

- `stored`: die beim Abbruch dauerhaft gespeicherten URLs. Das sind die Zeilen `state = 'done'` der Datei nach dem
  harten Ende des Kindes, als Pfad wie in `TestSite::request_counts` (`stored_paths`).
- `before`: `site.request_counts()` nach dem harten Ende, unmittelbar vor dem Fortsetzen (siehe Meldung 2).
- `after`: `site.request_counts()` nach dem Fortsetzen.

Geprüft wird:

| | Prüfung | Herkunft |
|---|---|---|
| (a) | Jede beim Abbruch gespeicherte URL wurde insgesamt **genau einmal** abgerufen. | CRAWL-125: „crawlt keine bereits gespeicherte URL erneut“ |
| (b) | Mehrfach abgerufene URLs ⊆ (vor dem Abbruch angefragt) ∖ (beim Abbruch gespeichert). | K-49 |
| (c) | Keine URL wurde öfter als zweimal abgerufen (ein Abbruch). | K-49, PERF-005 „keine Duplikate“ |
| (d) | Summe der Wiederholungen ≤ `THREADS + CHANNEL_CAPACITY + BATCH_PAGES_BACKLOG`, aus den Produktkonstanten abgeleitet (`repeat_bound`). | K-49 |

Die Zeile mit `THREADS + 200` ist ersetzt; der Kommentar an `repeat_bound` nennt K-49. Unverändert bleiben im
bestehenden Test: der Zustand nach dem Abbruch (`Running` → `Incomplete` nach 60 s), die 2-s-Regel,
`integrity_check` vor und nach dem Fortsetzen, die Gleichheit mit dem Referenzcrawl (URL-Menge und Status), keine
Duplikate in `urls` und die leere Warteschlange.

### Herkunft der Grenze

- K-49: `docs/plan/M1.md:1708` (Entscheidung Opus-Planer vom 14.10.2026). Wiederholt werden dürfen genau die URLs,
  die beim Abbruch in Bearbeitung oder abgerufen, aber noch nicht gespeichert waren. Die Grenze je Abbruch ist
  Threads + `CHANNEL_CAPACITY` + `BATCH_PAGES_BACKLOG`.
- `os_engine::writer_thread::CHANNEL_CAPACITY` (`crates/os-engine/src/writer_thread.rs:97`, heute 1 024) und
  `os_engine::writer_thread::BATCH_PAGES_BACKLOG` (`crates/os-engine/src/writer_thread.rs:57`, 4 000). Beide sind
  öffentlich (`pub mod writer_thread`, `crates/os-engine/src/lib.rs:37`). Der Test bindet sie direkt ein, genau
  wie der Lasttest (`REPEAT_BUFFER_ALLOWANCE`, `crates/os-loadtest/src/engine.rs:48-55`). Herleitung im
  Kopfkommentar `crates/os-engine/src/writer_thread.rs:27-31`.
- Mit 4 Threads ergibt das 4 + 1 024 + 4 000 = 5 028.

## Ursachentest

Neuer Test `with_a_slow_store_the_gap_at_the_kill_exceeds_200_and_only_unstored_urls_are_fetched_again` in derselben
Datei (`// spec: CRAWL-125, PERF-005`).

- **Hilfsprogramm:** `crates/os-engine/examples/crawl_child.rs` hat den neuen Schalter `--slow-sink-ms <n>`.
  - Eine Prüfsenke `SlowSink` nach dem Muster von os-loadtest hängt über `EngineDeps::sink_factory` vor der echten
    `SqliteSink`. Sie wird nachgebaut und nicht als Abhängigkeit eingebunden, also ohne Manifeständerung.
  - Sie wartet vor jedem Batch `n` ms, schreibt dann und meldet `STORED pages=<summe> batches=<k>`.
  - `checkpoint` und `durable` reicht sie durch.
- **Ablauf:**
  - Referenzcrawl im eigenen Prozess, dann das Kind mit `--slow-sink-ms 5000`.
  - Nach einer `STORED`-Zeile folgt der nächste Commit frühestens 5 s später.
  - Der Test bricht nur innerhalb von 3,5 s nach einer `STORED`-Zeile ab (`KILL_WINDOW`), und erst wenn beides gilt:
    mindestens 100 Seiten sind gespeichert, und das Kind hat mindestens 300 Seiten mehr gemeldet (`crawled`) als
    gespeichert (`GAP_AT_KILL`).
  - Beim Abbruch ist also genau der gemeldete Stand gespeichert, und die Lücke ist sicher größer als 200.
  - Reicht ein Fenster nicht, wartet der Test auf den nächsten Commit. So hängt der Test nicht von der
    Abrufgeschwindigkeit ab.
  - Geschlafen wird nur gezielt in der Senke.
- **Prüfungen:**
  - `integrity_check` und Zustand `Running` nach dem Abbruch.
  - Fortsetzen bis `Completed`/`QueueEmpty`, Gleichheit mit dem Referenzcrawl, keine Duplikate, leere
    Warteschlange.
  - (a)–(d) wie oben.
  - Lücke > 200 und Wiederholungen > Threads + 200: der Test trifft also den Fall der roten CI-Läufe.
  - Die 2-s-Regel prüft dieser Test bewusst nicht: Eine absichtlich verlangsamte Senke verletzt sie per
    Konstruktion.
- **Zwischenstand:** Die erste Fassung (2 s Verzögerung, Abbruch fest nach dem zweiten Commit) hatte unter Last nur
  eine Lücke von 48 (Lauf `run2`). Deshalb ist der Abbruchpunkt jetzt unabhängig von der Rate.

## Gegenprobe

Vorübergehend nur im Mini-Baum `repeat_bound()` = `THREADS + 200`, nicht committet (Log `fix-lifecycle-crash-series.log`):

```
lifecycle_crash: 2036 Abrufe, davon 535 wiederholt; Lücke beim Abbruch 535 (angefragt 1194, gespeichert 659); Grenze K-49 204
panicked at crates/os-engine/tests/lifecycle_crash.rs:175:5:
535 wiederholte Abrufe (Grenze K-49: 204)
test with_a_slow_store_the_gap_at_the_kill_exceeds_200_and_only_unstored_urls_are_fetched_again ... FAILED
```

Mit der alten Grenze ist der Ursachentest rot, mit der Grenze nach K-49 grün. Die Datei wurde danach
zurückgespielt; die Serie unten lief mit dem committeten Stand.

## Läufe

Mac mini (M1, 16 GB), Debug-Build, `--locked`, nacheinander unter `heavy.lock`.

- `cargo fmt --all --check`: ok.
- `cargo clippy -p os-engine --all-targets --locked -- -D warnings`: ok.
- `cargo test -p os-engine --locked --test lifecycle_crash`, 10-mal hintereinander: 10/10 grün. Die Läufe 8–10 liefen
  mit `nice -n 19` und 8 Lastprozessen `yes > /dev/null`; die Load stieg bis 11. Die Lastprozesse wurden danach
  beendet.
- `cargo test -p os-engine --locked` vollständig: grün, alle Testbinaries `ok`, 688 s.

Lücke = vor dem Fortsetzen angefragt minus beim Abbruch gespeichert. In allen Läufen gilt wiederholt = Lücke: Jede
ungespeicherte URL wurde genau einmal nachgeholt, keine gespeicherte erneut.

| Lauf | Bestehender Test: wiederholt = Lücke (angefragt/gespeichert) | Ursachentest: wiederholt = Lücke (angefragt/gespeichert) | Ursachentest Referenz / Kind / Fortsetzen [s] | Ursachentest gesamt [s] | Binary gesamt [s] |
|---|---|---|---|---|---|
| 1 | 60 (713/653) | 459 (1 120/661) | 45,1 / 11,0 / 49,4 | 105,5 | 246,8 |
| 2 | 61 (724/663) | 841 (1 501/660) | 47,7 / 11,0 / 3,8 | 62,5 | 142,8 |
| 3 | 60 (728/668) | 319 (1 009/690) | 6,6 / 25,0 / 21,4 | 53,0 | 135,0 |
| 4 | 75 (711/636) | 514 (1 173/659) | 46,5 / 10,9 / 40,5 | 97,9 | 226,8 |
| 5 | 59 (727/668) | 775 (1 431/656) | 6,7 / 10,9 / 23,5 | 41,1 | 117,4 |
| 6 | 60 (714/654) | 513 (1 175/662) | 42,2 / 11,0 / 42,4 | 95,6 | 204,4 |
| 7 | 56 (727/671) | 320 (786/466) | 45,2 / 24,8 / 22,4 | 92,4 | 166,8 |
| 8 (Last) | 63 (723/660) | 617 (1 267/650) | 69,5 / 11,3 / 42,5 | 123,3 | 256,3 |
| 9 (Last) | 55 (715/660) | 315 (873/558) | 46,7 / 23,5 / 46,0 | 116,2 | 223,8 |
| 10 (Last) | 34 (706/672) | 418 (1 069/651) | 25,8 / 11,3 / 62,2 | 99,3 | 157,0 |

Dazu kommen Entwicklungsläufe mit dem Endstand: der Ursachentest allein 63 s und 76 s, mit Lücken 637 und 306.

Zur Laufzeit:

- Der eigene Anteil des Ursachentests (Kind bis zum Abbruch) liegt bei 11–25 s.
- Referenzcrawl und Fortsetzen sind dieselben Phasen wie im bestehenden Test, der allein 71 s brauchte.
- Gesamt lag der Ursachentest bei 41–123 s, 9 von 10 Läufen unter zwei Minuten. Die eine Überschreitung (123 s) war
  Lauf 8 unter Volllast.

## Meldungen

1. **(d) ist in diesem Test nicht scharf.** Die K-49-Grenze (5 028) liegt über der Größe der Testsite (1 500
   Seiten), (d) kann hier also nicht fehlschlagen. Die eigentliche Schärfe liefern (a)–(c). Sie sind unabhängig von
   der Grenze und beweisen „nur Ungespeichertes, höchstens einmal nachgeholt“. (d) bleibt als formale K-49-Prüfung
   und wird scharf, wenn sich die Konstanten ändern. Den K-49-Umfang misst bei großen Sites weiterhin
   `perf-005 --kills 10` im Lasttest.
2. **Zeitpunkt des Zähler-Schnappschusses.** Die Abrufzähler werden nicht unmittelbar nach `child.wait()`
   gelesen, sondern nach den Dateiprüfungen, direkt vor dem Fortsetzen. Grund: Die Testsite zählt einen Request
   erst beim Einlesen. Ein Request, den das Kind kurz vor dem Ende abgeschickt hat, kann dort noch im Puffer
   liegen. Er würde sonst nach dem Schnappschuss gezählt und (b) fälschlich verletzen. Zwischen dem Ende des Kindes
   und dem Fortsetzen fragt niemand sonst an, das „vor dem Abbruch angefragt“ ist also gleich.
   Die gespeicherte Menge wird ebenfalls erst nach den Dateiprüfungen gelesen (`stored_paths`, direkt vor dem
   Zähler-Schnappschuss). Die Datei ändert sich nach dem Ende des Kindes nicht mehr, der Stand ist derselbe wie
   beim Abbruch.
3. **Produktkonstanten:** `CHANNEL_CAPACITY` und `BATCH_PAGES_BACKLOG` sind öffentlich; es war keine Änderung nötig.
4. **Laufzeit des Referenzcrawls schwankt stark** (6,6–69,5 s für dieselbe Site im eigenen Prozess). Das ist
   vorbestehend und nicht untersucht. Die Schwankung bestimmt die Testdauer. Eine mögliche Entlastung wäre, das
   Referenzergebnis zwischen beiden Absturztests zu teilen (statisch, einmal je Testbinary); das ist nicht
   umgesetzt, weil es außerhalb des Auftrags liegt.
5. **CI-Bestätigung steht aus:** Nicht gepusht, daher kein Lauf in der GitHub-CI (Linux), wo der Fehler auftrat.

# Unabhängige Abnahme: AI-037 Zeitbudget (fix/ai037-zeitbudget) und K4-107 Drossel der Ansichtspflege (fix/view-maintenance-throttle)

Stand 02.12.2026, Zweig `acc/ai037-k4107` (main + `git merge fix/ai037-zeitbudget fix/view-maintenance-throttle`, ohne Konflikt).
Tests allein aus der Spec (08 AI-036/037/039 mit den Nachträgen 01.12./02.12.2026 und K4-103, 07 PERF-004, 05 UI-018 mit
dem Nachtrag K4-107 in der Fassung des Zweigs, 05 UI-011). Bauerberichte und Bauertests (`ai037_zeitbudget.rs`,
`view_maintenance_throttle.rs`) nicht gelesen; Hinweis: Der Diff von `crates/os-analyze/src/tabs/ai_decisions.rs` (Produktcode,
gelesen) enthält am Dateiende auch Unit-Tests des Bauers – sie wurden dabei mitgesehen, aber nicht verwendet.
Alle Läufe auf dem Mac mini unter `heavy.lock`, isoliertes Home, Schlüssel nur im Speicher-Ersatz, nur ai-mock.

Neue Dateien:

- `crates/os-app/tests/acceptance_ai037_counts.rs` (12 Tests)
- `crates/os-app/tests/acceptance_k4_107.rs` (10 Tests)

## Paket A – AI-037 (fix/ai037-zeitbudget)

**Urteil: abgenommen mit Befunden.** Die Optimierung selbst ist korrekt: In keiner Variante zeigte die geänderte Sitzung
nach einer Schwellwertänderung einen anderen Wert als ein kalter Neustart. Der eine Befund (A-1) besteht unverändert ohne
die Änderungen des Zweigs und gehört nicht zu ihm, trifft aber das Prüfziel („kein veralteter Zähler“).

Prüfweg: Nach jeder Änderung wird die laufende Sitzung vollständig beobachtet – `catalog.filterCounts` (alle Filter aller
Tabs), `sidebar.overview` (rechte Übersicht), `sidebar.issues`, `sidebar.segments`, Tab-Leiste, Spaltenkatalog, alle
Zeilen und Spalten von „AI Decisions“, die Zeilen jedes ihrer Filter, eine Sortierung nach `<Q>`, die KI-Spalten im Tab
„Internal“, Tab-Export „AI Decisions“ (CSV, alle Spalten) und Bulk-Export „AI Decisions: All Answers“. Referenz: neue App
(eigener Ordner), Kopie der Crawl-Datei per `VACUUM INTO` an neuem Pfad, `view_cache` geleert, dasselbe Profil. Zusätzlich
an den Grenzwerten der Fixture `tests/fixtures/ai/d02a-acceptance/states.rs` die Prüfwerte aus AI-037 (z. B. 0,50 → true,
0,4999 → false; 0,35 und 0,6499 Uncertain, 0,65 nicht; `below = 1.5` enthält 1,49, nicht 1,5), damit die Gleichheit
nicht leer ist. Mock-Zähler bei jeder reinen Schwellwertänderung unverändert.

| Kriterium / Variante | Test | Ergebnis |
|---|---|---|
| Jedes Feld einzeln (`true_at`, Band, `low_confidence_below`, `below` inkl. Entfernen; Frage mit 2 Versionen; Systemfrage `soft-404`) = kalter Neustart, Prüfwerte AI-037, ohne Request | `each_threshold_field_matches_a_cold_start` | grün |
| Mehrere Änderungen hintereinander, zurück auf schon gezählte Werte, danach neuer Wert | `several_changes_in_a_row_and_back_match_a_cold_start` | grün |
| Schwellwert + andere Profileinstellung (`url.max_chars`) im selben Schritt; danach nur die andere zurück | `threshold_and_other_setting_in_one_step` | grün |
| Frage deaktivieren/aktivieren zwischen zwei Änderungen (Profilwert gilt weiter) | `activate_and_deactivate_between_changes` | grün |
| K4-103: `true_at = 1.5`, Band 0,7…0,3, `below = -1`, `low_confidence_below = -0.1` → Feldfehler am Feld, nichts gespeichert, nichts geändert; `below = 1.5` gültig | `invalid_threshold_changes_nothing` | grün |
| Schalter „KI“ aus/an dazwischen, Änderung bei ausgeschaltetem Schalter | `ai_switch_off_and_on_between_changes` | grün |
| Schwellwert nach Segment-Neuzuordnung (zweimal) | `threshold_change_after_segment_reassignment` | grün |
| Zwei Fenster, zwei Dateien (eigene Crawl-Kennung, andere Antworten): kein Übersprechen | `two_windows_on_different_files_do_not_cross_talk` | grün |
| Vor der Änderung geöffnete Ansicht liefert keine alten Werte (Stale oder neu); neu geöffnete Ansicht (auch mit wiederverwendbarer Sitzung) = kalter Neustart | `open_view_does_not_serve_old_threshold_values` | grün |
| Schwellwertänderungen um einen KI-Lauf gegen den ai-mock (zweite Frage aktiviert, neue Antworten), ohne Request | `threshold_changes_around_a_run_with_new_answers` | grün |
| Schwellwertänderung **während** ein KI-Lauf Antworten schreibt; Stand nach dem Lauf | `threshold_change_while_answers_arrive` | **rot (Befund A-1)** |
| Gegenstück ohne Schwellwertänderung (Zuordnung) | `answers_after_a_mid_run_observation_without_threshold_change` | **rot (Befund A-1)** |
| Zeitbudget 3 s (nur statisch) | – | siehe unten |

### Befund A-1 (hoch, nicht vom Zweig verursacht): Antworten eines KI-Laufs erneuern Zähler und Filterzeilen nicht

Beobachtet: Die Sitzung beobachtet „AI Decisions“, während ein KI-Lauf läuft (ein Request im ai-mock gehalten), danach
endet der Lauf. Ergebnis auch nach einem Wartepunkt von 10 s (AI-039: „live (≤ 1 s nach Eingang)“):

- ohne Schwellwertänderung, mitten im Lauf: `Pending` zeigt 0, ein kalter Neustart 22 (die beim Laufstart angelegten
  offenen Einträge fehlen);
- mit Schwellwertänderung mitten im Lauf (diese zählt den Tab neu, `Pending` dann richtig 22), nach dem Lauf:
  `Pending` 22 statt 0, `Acc Pick: x` 0 statt 22 – in `catalog.filterCounts`, in der rechten Übersicht und in den Zeilen
  der Filteransichten (`view.open` mit Filter). Die Zellen der Ansicht „All“ und die Exporte sind dagegen aktuell.

Ursache (aus dem Verhalten, nicht aus dem Code geprüft): Das Schreiben von Antworten durch den KI-Lauf ändert offenbar den
Datenstand nicht, an dem Zählungen (Stücke der Übersicht, gemeinsame Zählung) und Filter-Bitmaps der Ansichten hängen;
zwischengespeicherte Zähler und Filterzeilen bleiben gültig. Zuordnung: Derselbe Lauf mit `facts.rs` und
`tabs/ai_decisions.rs` im Stand von `main` (Lauf 3, Schritt 2) ist ebenso rot – der Befund besteht vor dem Zweig. Der
Zweig macht ihn nicht schlimmer: Er behält nur Stücke anderer Tabs, und die Gegenprobe zeigt, dass die Schwellwertänderung
„AI Decisions“ selbst neu zählt.

Fundstelle: `crates/os-app/tests/acceptance_ai037_counts.rs`, Tests `threshold_change_while_answers_arrive` und
`answers_after_a_mid_run_observation_without_threshold_change` (bleiben rot stehen). Betroffen ist jede App, in der der
Tab während eines KI-Laufs gezählt wurde (z. B. offene Übersicht beim Klick auf „KI-Analyse starten“).

### Zeitbudget (statisch geprüft, nicht gemessen)

`crates/os-app/tests/ai037_zeitbudget.rs` nur per `grep` auf Strukturmerkmale geprüft (Datei nicht gelesen):
`const BUDGET: Duration = Duration::from_secs(3)` (Prüfung `elapsed < BUDGET`, Spec „< 3 s“), Test im Modul
`mod zeitbudget { use super::*; … }` mit `// spec: AI-037 [M4]` und `// spec: PERF-004`, zusätzlich
`#[cfg_attr(debug_assertions, ignore = "Benchmark: Zeitbudget AI-037 gilt im Release-Profil (07 PERF-004)")]`; 100.000
Zeilen kommen in der Datei vor. Einordnung nach `CLAUDE.md` erfüllt (Modul `zeitbudget` bzw. Benchmark-`ignore`).
Hinweis: Im Dev-Profil läuft der Budgettest dadurch auch in `scripts/ci/zeitbudget.sh` nicht, gemessen wird nur über das
neue `scripts/ci/zeitbudget-release.sh` (Release-Profil, Mini-Gate). `CLAUDE.md` nennt dieses Skript nicht – wer nur nach
`CLAUDE.md` vorgeht, misst das Budget nie; das sollte der Orchestrator ins Gate bzw. in `CLAUDE.md` aufnehmen.

### Gegenproben A

| Patch (nur auf dem Mini, danach zurückgesetzt) | Test | Ergebnis |
|---|---|---|
| A1: Stücke von „AI Decisions“ werden nach einer Schwellwertänderung nie verworfen (Filterprädikate dieses Tabs nicht in der Signatur) | `each_threshold_field_matches_a_cold_start` | rot wie erwartet: `D2A Pred: True` laufend 5, kalt 4 |
| A2: bei anderer Profiländerung (`url.max_chars`) werden Zähler behalten | `threshold_and_other_setting_in_one_step` | rot wie erwartet: `URL / Over 115 Characters` laufend 16, kalt 0 |

## Paket B – K4-107 (fix/view-maintenance-throttle)

**Urteil: abgenommen mit Befunden.** Die drei Kriterien des Nachtrags sind erfüllt, Schließen, Leeren und Beenden warten
nicht auf die Pause, nichts geht verloren. Befund B-1: Eine neue Abfrage des Nutzers bleibt an die Pause der alten
gebunden.

| Kriterium / Variante | Test | Ergebnis |
|---|---|---|
| K1: Suche scheitert (Frist, Haken) bei Änderungen alle 250 ms über 7 s → Mindestabstand 2 s zwischen Läufen, ≤ 5 Läufe, weiter versucht, solange Änderungen kommen; Warnung mit Fehlercode genau einmal, kein „fortgesetzt“ | `failing_view_runs_at_most_once_per_window_while_changes_arrive` | grün (Zahlen unten) |
| K2: eine Änderung → genau zwei Läufe (Lauf der Änderung + ein weiterer Versuch), dann keiner bis zur nächsten Änderung; neue Änderung → neuer Versuch, keine zweite Warnung | `single_change_gets_exactly_one_further_attempt` | grün |
| Pause max(2 s, 3 × Dauer): Lauf von 1 s → nächster frühestens nach 3 s | `pause_is_three_times_the_last_run` | grün |
| K2: Erholung zeigt genau den Stand einer frisch geöffneten Ansicht (keine fehlende, keine doppelte Zeile, 5 liegen gebliebene URLs); Protokoll je Episode genau „ausgesetzt“ → „fortgesetzt“, über zwei Episoden | `recovery_shows_the_fresh_state_and_logs_each_episode_once` | grün |
| Echter Fehlschlag ohne Haken: Regex `^https://site.test/(a\|aa)+\1$` erreicht an `/a…ab` (40 × a) die Schrittgrenze → Warnung mit Fehlercode einmal, Ansicht bleibt stehen; Nutzersuche meldet weiter sofort „Ausdruck zu aufwendig“ (2×); nach Änderung der URL aktueller Stand, „fortgesetzt“ einmal | `real_regex_step_limit_failure_without_hook` | grün |
| K3 + mehrere Ansichten: A scheitert (Pause 60 s), B ohne Suche und C mit Suche in der Frist bleiben je Änderung aktuell, während A in der Pause liegt; keine Protokolleinträge für B/C | `healthy_views_stay_current_while_another_is_suspended` | grün |
| Wechsel des Suchausdrucks während der Pause: neue Abfrage wirkt sofort; danach eintreffende Änderung erscheint ohne die Pause der alten | `new_query_during_pause_is_not_held_by_the_old_pause` | **rot (Befund B-1)** |
| Ansicht schließen während der Pause: Aufgabe endet (lebende Tokio-Aufgaben zurück auf den Stand davor), kein weiterer Lauf, kein Protokolleintrag danach | `closing_the_view_during_pause_ends_it` | grün |
| Crawl leeren während der Pause: dasselbe | `closing_the_crawl_during_pause_ends_it` | grün |
| Beenden der App-Schicht während der Pause (60 s): `quit::confirm` kehrt im Wartepunkt 20 s zurück, App wird abgebaut | `quitting_during_pause_returns_promptly` | grün |

„Protokoll“ ist die Logdatei der App (`logs/openspider.log`, Standardlevel `info`); die erste App des Testprozesses legt den
Logger an. Zeit nur über Zählungen, Reihenfolgen, Mindestabstände und Wartepunkte; keine Wanduhr-Obergrenze, daher kein
Modul `zeitbudget`.

### Befund B-1 (mittel): Neue Abfrage des Nutzers bleibt an die Pause der alten Abfrage gebunden

Ablauf: Ansicht A mit Suche `site.test`; Pflege scheitert, gemessene Dauer 20 s → Pause 60 s. Der Haken lässt ab dann
alles gelingen. Der Nutzer ändert die Suche auf `blog` (`view.update`) – die neue Abfrage gilt sofort (Zeilenzahl wie
eine frisch geöffnete Ansicht). Danach kommt `/blog/neu` dazu: Innerhalb von 20 s läuft **keine** Pflege (Läufe bleiben 1,
keine Ankündigung); die Änderung erscheint erst nach Ablauf der 60-s-Pause der alten Abfrage.

Erwartung (Spec UI-018/K4-107): Gedrosselt wird die automatische Aktualisierung einer Ansicht, *deren Aktualisierung
scheitert*; „bis … der Nutzer die Ansicht neu abfragt“. Die neue Abfrage ist nicht gescheitert, ihre Aktualisierung darf
nicht auf die Pause der alten warten. Im Produkt setzt nur ein erfolgreicher Pflegelauf (bzw. Schließen) die Drossel
zurück, ein neuer Aufbau über `view.update` nicht; der schlafende Pflegelauf hält zudem das Worker-Flag, sodass neue
Änderungen ihn nicht wecken. Bei der Floor-Pause von 2 s ist das kaum sichtbar, bei langen Läufen (3 × Dauer, große Crawls)
aber bis zu Minuten.

Fundstelle: `crates/os-app/tests/acceptance_k4_107.rs`, `new_query_during_pause_is_not_held_by_the_old_pause` (rot stehen
gelassen); Produkt `crates/os-app/src/views/mod.rs` (Drossel nur in der Pflegeschleife zurückgesetzt).

### Gegenprobe B

Patch `throttle_pause` → `Duration::ZERO` (auf dem Mini, danach zurückgesetzt): 8 von 10 Tests rot (Abstände 0,13 ms statt
≥ 2 s, A läuft während der Pause erneut, Wartepunkte der Pausen-Tests verfehlt); grün bleiben erwartungsgemäß nur
`real_regex_step_limit_failure_without_hook` und `recovery_…` (prüfen Zustand und Protokoll, nicht den Abstand).

## Unklarheiten der Spec

1. **„genau ein weiterer Versuch“ (K4-107, Kriterium 2):** Kommt die letzte Änderung *während* einer Pause, läuft danach
   zuerst der Versuch, der diese Änderung verarbeitet, und – wenn er scheitert – noch einer. Beobachtet: 1–2 Läufe nach der
   letzten Änderung (Zahlen unten). Ob der erste dieser Läufe schon „der weitere Versuch“ ist, lässt der Text offen; der
   Test erlaubt 1 oder 2 und prüft, dass danach keiner mehr folgt. Bitte festlegen.
2. **„Laufender Crawl“:** Der Nachtrag spricht von der Aktualisierung einer Ansicht bei laufendem Crawl. Geprüft wurde über
   den Änderungsfeed bei einer geöffneten Datei im Zustand `Completed` (Änderungen wie vom Crawl); ein echter laufender Crawl
   mit Regex-Ansicht wurde nicht gefahren.
3. **„neu abfragt“ und Protokoll:** Wird die Ansicht durch den Nutzer neu abgefragt (neuer Ausdruck), endet das Aussetzen
   aus Nutzersicht; das Produkt protokolliert „fortgesetzt“ erst beim nächsten erfolgreichen Pflegelauf. Die Zählung je
   Episode stimmt, der Zeitpunkt ist offen.
4. **Segmente auf KI-Spalten (AI-040, CRAWL-134):** Ob eine Segmentregel auf `<Q>` einer Prädikatfrage nach einer
   Schwellwertänderung neu zugeordnet werden muss, regelt die Spec nicht. Geprüft wurde nur Gleichheit mit dem kalten
   Neustart bei Segmenten auf `Address`.

## Nicht geprüft

- Das Zeitbudget 3 s bei 100.000 Zeilen selbst (läuft im Gate auf der Referenzhardware, `zeitbudget-release.sh`).
- Oberfläche (Playwright): Anzeige der Filterzähler in der rechten Übersicht nur über `sidebar.overview`, nicht im DOM.
- Echtes Reißen der Suchfrist (≥ 2 s) ohne Haken; echter Fehlschlag nur über die Regex-Schrittgrenze.
- CLI/MCP-Ausgabewege nach Schwellwertänderung (nicht Teil der Aufgabe).

## Läufe (Mac mini, `heavy.lock`, Baum `wt/ai-d03`)

| Lauf | Zeit (date) | Schritte | Exit |
|---|---|---|---|
| run0 | 07:27:32–07:28:21 | Aufwärmen `--no-run` (`acceptance_d02a_app`, `cmd_view_session`) | 0 |
| run1 | 07:36:37–08:01:17 | fmt 0; clippy 0; Test (A 9/11 grün, 2 rot durch eigene Testfehler: Vorbedingung der Fixture B, `hold(3)`; B wegen Fail-fast nicht gelaufen) | 101 |
| run2 | 08:01:55–08:03:29 | K4-107: 9/10 grün, rot B-1; A (2 korrigierte Tests): `two_windows` grün, `…while_answers_arrive` rot (A-1) | 101 / 101 |
| run3 | 08:04:50–08:51:47 | (1) Lauf-Tests rot (A-1); (2) dieselben mit `facts.rs`/`ai_decisions.rs` aus `main`: rot (A-1 vor dem Zweig); Gegenprobe A1 rot; A2 rot; B 8/10 rot; zurückgesetzt | 101 je Schritt (erwartet) |
| run4 | 08:52:02–09:15:49 | Endlauf nach `rsync`-Rücksetzung: fmt 0, clippy 0; K4-107 9/10 grün (rot nur B-1); AI-037 10/12 grün (rot nur A-1, 2 Tests) | 0 / 0 / 101 / 101 |

Kennzahlen K4-107 Kriterium 1 (run4, `--nocapture`): 26 Änderungen in 7 s, 4 Läufe währenddessen, 2 nach der letzten Änderung, Abstände 2,0012 s; 2,0028 s; 2,0030 s; 2,0024 s; 2,0026 s.

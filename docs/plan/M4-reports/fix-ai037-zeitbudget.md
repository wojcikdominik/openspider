# fix-ai037-zeitbudget – Zeitbudget 08 AI-037 / PERF-004 (Befund Q11-01)

Zweig `fix/ai037-zeitbudget` (Basis `main` `3e6547c7`), Worktree `openspider-wt/fix-ai037-zeitbudget`. Stand: **optimiert,
App-Weg im Release-Profil 1,07–1,08 s (vorher 4,77–4,82 s)**; Nachweis im Release-Profil über `scripts/ci/zeitbudget-release.sh`
im Mini-Gate (Abschnitt „Nachweis im Mini-Gate“).

## Test (zuerst)

`crates/os-app/tests/ai037_zeitbudget.rs`, Modul `zeitbudget`, `// spec: AI-037 [M4]`, `// spec: PERF-004`, Grenze 3 s
unverändert (`BUDGET`), kein `#[ignore]`:

- Fixture `synthetic:n=100000` mit vorbefülltem Cache: 100.000 interne HTML-URLs, je URL drei gespeicherte Antworten
  (`predicate`, `choice`, `score`; `Success (cached)`), Wahrscheinlichkeiten 0,000 … 0,999 gleichverteilt.
- App mit Schalter an, ai-mock als OpenAI-Endpunkt eingetragen; Sitzung auf der Datei, Zustand `Completed`.
- Vor der Messung zeigt die Oberfläche den Tab bereits (Aufruf wie unten, kalt, nicht gemessen).
- **Gemessen** vom Absenden von `config.set` (`ai.thresholds.q-pred.true_at` 0,5 → 0,36, wie der Bereich „KI-Entscheidungen“)
  bis zum letzten Aufruf, den die Oberfläche danach macht: `catalog.columns` und `view.open` + `view.rows` (erste 100 Zeilen) des
  Tabs „AI Decisions“ sowie `catalog.filterCounts` (die App zählt dort alle Filter aller Tabs in einem Durchgang je Tab;
  dieselbe Zählung speist die rechte Übersicht).
- Geprüft: `Q Pred: True` 50.000 → 64.000, 100 Zeilen, ai-mock 0 Requests, Dauer < 3 s.
- Zusätzlich (nur Ausgabe, keine Grenze): Kernpfad „nur Tab AI Decisions“ – Filterzähler dieses Tabs und erste Seite über
  `os_analyze` (`configured_for_switch`, `filter_counts_in`, `query_view_in`).

## Auslegung – zwei offene Fragen

1. **Build-Profil.** 07, Vorbemerkung (OS-Festlegung, Entscheidung des Nutzers 02.11.2026): „Zeitbudgets dieser Spec und von
   UI-143/UI-145 werden im Release-Build auf der Referenzhardware gemessen; E2E-Läufe gegen den Entwicklungs-Server prüfen nur
   Regressionen mit eigenen Schwellen.“ AI-037 verweist auf PERF-004 (07) – nach dieser Regel also Release. Die
   Zeitbudget-Spur (`scripts/ci/zeitbudget.sh`, CI-Schritt „Rust Zeitbudgets“) baut dagegen im Dev-Profil (`cargo test` ohne
   `--release`). Lesarten: **(P-R)** Release-Build (Spec 07); **(P-D)** Dev-Profil der Zeitbudget-Spur.
2. **Umfang von „aktualisiert Spalten und Filterzähler“.** Lesarten: **(U-T)** Spalten und Zähler des Tabs „AI Decisions“
   (der Tab, dessen Filter sich ändern); **(U-A)** was die App tatsächlich neu abruft: `catalog.filterCounts` zählt alle Filter
   aller Tabs neu (eine geänderte Konfiguration verwirft die gemeinsame Zählung; das zweite Kriterium von AI-037 „Filterzähler
   erscheinen in der rechten Übersicht wie bei anderen Tabs“ hängt an derselben Zählung).

## Messwerte (Mac mini M1, 16 GB, seriell unter `heavy.lock`, ohne parallele Last; Zeiten aus der Testausgabe)

Lauf `ai037-m2` (02.12. 06:27–06:30), je Profil drei Läufe hintereinander:

| Lesart | Profil | Lauf 1 | Lauf 2 | Lauf 3 | Grenze |
|---|---|---|---|---|---|
| U-A (App: `config.set` + Spalten + erste Seite + alle Filterzähler) | Release | 4,776 s | 4,767 s | 4,824 s | 3 s – **rot** |
| U-A | Dev | 12,029 s | 12,290 s | 12,231 s | 3 s – **rot** |
| U-T (Kern: Zähler des Tabs + erste Seite) | Release | 1,584 s | 1,551 s | 1,585 s | 3 s – **grün** |
| U-T | Dev | 4,202 s | 4,349 s | 4,163 s | 3 s – **rot** |

**Zerlegung (Release, Lauf 1):** `config.set` 0,003 s (keine Neuberechnung, kein Request); `catalog.columns` + `view.open` +
erste Seite 0,067 s; `catalog.filterCounts` 4,706 s, davon die 16 Filter von „AI Decisions“ ≈ 1,50 s und die Filter aller übrigen
Tabs ≈ 3,2 s – diese hängen nicht von Schwellwerten ab und werden nur deshalb neu gezählt, weil die gemeinsame Zählung bei jeder
Konfigurationsänderung vollständig verworfen wird (`sidebar/counts.rs`, `exact`: Treffer nur bei `*l.config == *s.config`). Dev
entsprechend ≈ 2,9× langsamer (0,012 s / 0,19 s / 11,8 s; Tab allein 3,9–4,1 s).

**Kosten im Tab „AI Decisions“** (nach Code, noch nicht gemessen je Teil): je Zeile und Filter eine korrelierte Unterabfrage auf
`ai_answers` mit `ORDER BY CASE question_version … LIMIT 1` (Auswahl der maßgeblichen Version) und ein `json_extract` auf
`answer_json` – bei 16 Filtern 1,6 Mio. Unterabfragen mit JSON-Parsing je Zählung.

## Mögliche Optimierungen (ergebnisgleich, noch nicht gebaut – wartet auf die Auslegung)

1. **Nur betroffene Tabs neu zählen:** Ändert sich nur `ai.thresholds` (bzw. eine Konfiguration, die nur Filter eines Tabs
   berührt), die Zähler der übrigen Tabs aus der vorigen gemeinsamen Zählung übernehmen (gleicher Datenstand). Erwartet:
   U-A Release ≈ 1,6 s, Dev ≈ 4,3 s.
2. **Maßgebliche Version ohne Sortierung:** Liegt in `ai_questions` nur eine Version der Frage, direkt über den Primärschlüssel
   (`url_id, question_id, question_version, params_hash`) lesen statt `ORDER BY CASE … LIMIT 1` (Ergebnis gleich, weil jede
   Antwortzeile über den Fremdschlüssel an eine gespeicherte Version gebunden ist). Wirkung vor allem auf U-T.
3. Weitere nur nach Messung (z. B. Zähler mehrerer Filter derselben Frage aus einer Unterabfrage).

Einschätzung: Mit (1) und (2) erscheinen U-A und U-T im Release-Build unter 3 s erreichbar; im Dev-Profil ist das für U-A
(≈ 4,3 s nach (1)) und vermutlich auch für U-T fraglich, solange je Zeile JSON geparst wird.

**Bitte entscheiden:** Profil (P-R oder P-D) und Umfang (U-T oder U-A). Danach optimiere ich gezielt und messe erneut (vorher/
nachher je Lesart, drei Läufe), mit Gleichheitstests je Optimierung.

## Entscheidung des Orchestrators (02.12.2026)

Umfang: **der Weg der App** (U-A) – `config.set` → `catalog.columns` → `view.open`/erste Seite → `catalog.filterCounts` (alle
Filterzähler). Profil: **Release** (07, Vorbemerkung; AI-037 verweist auf PERF-004). Spec-Satz am Kriterium ergänzt
(`docs/spec/08-ai.md`, unter dem Nachtrag vom 02.12.2026): „Gemessen wird der Weg der App von der Änderung bis zu aktualisierten
Spalten der sichtbaren Seite und allen Filterzählern, im Release-Profil nach 07 PERF-004 (Entscheidung des Orchestrators
02.12.2026).“

## Optimierungen (Ergebnisse unverändert)

**(a) Nur betroffene Zähler neu – `crates/os-analyze/src/views/facts.rs`.** Die gezählten Stücke der Übersicht (je Tab, im
Speicher und in `view_cache`) tragen eine Signatur aus Konfiguration und Tab-Definition. Neu: die Konfiguration in der Signatur
ohne `ai.thresholds` (`signature_config`). Schwellwerte wirken nur über die Prädikate der Filter von „AI Decisions“, und die
stehen samt Zahlen in der Tab-Signatur – dieser Tab wird bei einer Schwellwertänderung neu gezählt, alle übrigen Stücke bleiben
gültig. Jede andere Profiländerung ändert die Zeichenkette (alles neu); ein neuer Datenstand (`change_seq`, Analyse-Stempel)
verwirft die Stücke wie bisher (`with_entry`, `stored`). `sidebar/counts.rs` (gemeinsame Zählung der App) bleibt unverändert:
Sie zählt nach einer Konfigurationsänderung wie bisher über `overview_facts` neu, das jetzt nur das fehlende Stück rechnet.

**(b) Direkter Leseweg – `crates/os-analyze/src/tabs/ai_decisions.rs`.** Liegt in der Crawl-Datei keine andere Version der Frage
als die aktuelle (`Question::stored_once`), liest `pick` die Antwort über den Primärschlüssel (`url_id, question_id,
question_version`) statt die Zeilen der URL nach Version zu sortieren. Jede Zeile in `ai_answers` hängt per Fremdschlüssel an
einer gespeicherten Version, daher gleiches Ergebnis. Mit mehreren Versionen oder ohne Datei bleibt die Sortierung.

**Gleichheitstests (`os-analyze`, `tabs::ai_decisions::tests`, `// spec: AI-037 [M4]`):**

| Test | belegt |
|---|---|
| `direct_pick_equals_the_ordered_pick_with_one_version` | (b): je Frage Status, Antwort, Wert und Wahrscheinlichkeiten-JSON je URL sowie jeder Filterzähler über den direkten Weg = über die Sortierung |
| `two_versions_keep_the_ordered_pick` (auch `// spec: AI-031 [M4]`) | (b): mit zwei Versionen Sortierweg; aktuelle Version gilt, fehlt sie, die ältere (Wert, Version, Filter) |
| `threshold_change_recounts_only_the_ai_decisions_tab` | (a): nach reiner Schwellwertänderung fehlt genau ein Stück; die Zähler gleichen einer vollständigen Neuzählung; `Q Pred: True` 3 → 4 |
| `any_other_profile_change_still_recounts_every_tab` | (a): andere Profiländerung (`content.low_word_count`, `ai.active_questions`) → kein Stück behalten |
| `a_new_data_version_discards_the_kept_counts` | (a): neue Änderungsnummer der Datei (wie nach Crawl-Fortschritt, KI-Lauf oder Segment-Neuzuordnung) → kein Stück behalten, Zähler aus dem neuen Stand |

Dazu unverändert grün: alle D02a-Tests in `tabs::ai_decisions`, `acceptance_d02a_tab`, `acceptance_d02a_export`,
`acceptance_d02a_app`, `filters_registry`, `acceptance_k4_106_app`, `acceptance_v01_app`, Sidebar-/Zählertests (`--lib`,
`cmd_sidebar_basic`, `cmd_sidebar_partition_basic`, `cmd_sidebarext_queries`, `n28_counts`, `segment_sidebar_snapshot`).

## Test (umgebaut nach der Entscheidung)

`crates/os-app/tests/ai037_zeitbudget.rs`:
- `threshold_change_updates_columns_and_counts_of_100000_rows` (Hauptlauf, jedes Profil, ohne Zeitgrenze): Fixture
  `synthetic:n=100000`, App-Weg wie oben, prüft `Q Pred: True` 50.000 → 64.000, 100 Zeilen der ersten Seite, ai-mock 0 Requests.
- `zeitbudget::threshold_change_updates_columns_and_counts_of_100000_rows_within_3_s`: derselbe Ablauf, Grenze **3 s unverändert**,
  `#[cfg_attr(debug_assertions, ignore = "Benchmark: Zeitbudget AI-037 gilt im Release-Profil (07 PERF-004)")]`. Geprüft: `os-parity`
  liest `#[ignore]` nur als eigenes Attribut (`coverage/scan.rs`, `a.path == "ignore"`); ein per `cfg_attr` ignorierter Test geht
  daher nicht in die Liste „ignoriert ohne gültigen Grund“, sein Laufergebnis „ignoriert“ trägt den Grund „Benchmark: …“, der als
  neutral gilt (`is_benchmark_reason`). Der Vitest-Wächter `src/ui/static/zeitbudget.test.ts` betrifft nur Frontend-Tests.

## Messwerte nachher (Lauf `ai037-m3`, 02.12. 06:35–06:52, Mini unter `heavy.lock`, seriell)

| Lesart | Profil | Lauf 1 | Lauf 2 | Lauf 3 | vorher (m2) | Grenze |
|---|---|---|---|---|---|---|
| App-Weg (entschieden) | **Release** | **1,076 s** | **1,079 s** | **1,073 s** | 4,776 / 4,767 / 4,824 s | 3 s – **grün** |
| App-Weg | Dev (nur Information) | 3,049 s | 3,099 s | 3,029 s | 12,029 / 12,290 / 12,231 s | – |

Zerlegung nachher (Release, Lauf 1): `config.set` 0,003 s; Spalten + erste Seite 0,067 s; `catalog.filterCounts` 1,006 s (nur
das Stück „AI Decisions“, mit (b) ≈ 1,0 s statt ≈ 1,5 s; die übrigen Tabs aus der vorigen Zählung). Der kalte erste Aufbau vor
der Änderung (alle Tabs) ist unverändert ≈ 4,3 s Release und nicht Teil des Kriteriums.

## CI – Einhängen des Release-Nachweises: **vorhandener Mechanismus passt nicht ohne Manifeständerung, Alternative zur Entscheidung**

Geprüft: `.github/workflows/ci.yml`, Job `ci`, Schritte „Build loadtest (release)“ (`cargo build --release -p os-loadtest`,
`-p os-engine --example crawl_child`) und „Lasttest small (PERF-001, PERF-003, PERF-005, PERF-009)“ (`cargo run --release -p
os-loadtest -- run --scenario all --size small`, `timeout-minutes: 10`). `os-loadtest` hängt nur an `os-model`, `os-fetch`,
`os-store`, `os-engine`, `os-testsite` (`crates/os-loadtest/Cargo.toml`); der Weg der App (`os-app`: `config.set`,
`catalog.*`, `view.*`, gemeinsame Zählung) ist dort nicht erreichbar. Ein Szenario im Lasttest-Programm bräuchte eine neue
Abhängigkeit `os-app` in dessen Manifest (und eine Änderung an `Cargo.lock`) – nach den Auflagen nicht erlaubt; eine
`synthetic:n=100000`-Fixture für KI-Antworten gibt es dort ebenfalls nicht. Nichts an `ci.yml` geändert.

**Alternative (Vorschlag, nicht gebaut):** derselbe Job, nach „Lasttest small“, ein Aufruf des vorhandenen Release-Tests:
`cargo test --release --locked -p os-app --test ai037_zeitbudget -- zeitbudget:: --test-threads=1` (seriell, ohne parallele
Last; im Release-Profil ist der Test nicht ignoriert). Kosten nach Mini-Messung: Release-Bau des Testziels ≈ 6 min (06:45–06:51,
warmes Debug-`target`, kaltes `target/release`), ≈ 3 GB in `target/release` (auf macOS-arm64 knapp, siehe Schritt
„Speicherplatz freigeben“), Laufzeit ≈ 14 s. Als Zeile im Schritt „Lasttest small“ würde der Bau dessen `timeout-minutes: 10`
gefährden; daher eigener Schritt (Bau) oder die Zeile im Schritt „Build loadtest (release)“ (`--no-run`) plus Ausführung im
Lasttest-Schritt. Bitte entscheiden, ob und in welcher Form.

## Läufe (Fortsetzung)

| Lauf | Zeit (Mini) | Schritte (Exit) |
|---|---|---|
| `ai037-m3` | 02.12. 06:35–06:52 | fmt 1 (nur Umbrüche, danach lokal per rustfmt behoben, `cargo fmt --all --check` 0 nach Abgleich); clippy `-p os-analyze -p os-app --all-targets -D warnings` 0; os-analyze (`--lib`, `acceptance_d02a_tab`, `filters_registry`) 0 – 92/0; os-export `acceptance_d02a_export` 0 – 6/0; os-app (`--lib`, `acceptance_d02a_app`, `acceptance_k4_106_app`, `acceptance_v01_app`, `cmd_sidebar_basic`, `cmd_sidebar_partition_basic`, `cmd_sidebarext_queries`, `n28_counts`, `segment_sidebar_snapshot`, `ai037_zeitbudget`; Hauptlauf mit `--skip zeitbudget::`) 0 – 177/0; Zeitbudget-Spur `scripts/ci/zeitbudget.sh -p os-app -- ai037` (Dev) 0 – 32/0, 1 ignoriert (AI-037 im Dev-Profil); Dev ×3 mit `--ignored` (nur Information, rot an 3 s); Release-Bau 0; Release ×3 0 |

`df -g /Volumes/osbuild`: vor dem Release-Bau 49 GB frei (> 45), `target/release` (3 GB) danach entfernt, 51 GB frei.

## Nachweis im Mini-Gate (Entscheidung des Orchestrators 02.12.2026)

Kein neuer Schritt in `ci.yml`, keine neue Abhängigkeit für `os-loadtest`: Laufzeitbudgets prüft das Gate auf dem Mac mini
(Referenzhardware, Gate vor jedem Release; Nutzerentscheidung 25.11.2026). Dafür neu `scripts/ci/zeitbudget-release.sh`
(ausführbar, Kopf und Stil wie `scripts/ci/zeitbudget.sh`, `set -euo pipefail`): führt die Zeitbudgets im Release-Profil aus –
heute genau `cargo test --release --locked -p os-app --test ai037_zeitbudget -- zeitbudget:: --test-threads=1` –, seriell, Exit-Code
des Tests als Exit-Code des Skripts; `--list` gibt nur die cargo-Argumente aus; weitere libtest-Argumente nach `--`. Der Kopf
nennt Mini-Gate statt GitHub-CI und den Grund (07 PERF-004: Release-Build auf der Referenzhardware). Das Einhängen in das
Gate-Skript des Mini macht der Orchestrator.

**Aufteilung:** Der Nachweis der 3-s-Grenze im Release-Profil läuft im Mini-Gate über dieses Skript. In der GitHub-CI läuft der
Korrektheitstest (`threshold_change_updates_columns_and_counts_of_100000_rows`) im Hauptlauf, und der Budgettest erscheint in der
Dev-Zeitbudget-Spur (`scripts/ci/zeitbudget.sh`) als „Benchmark“ ignoriert.

**Wächter geprüft:** `apps/desktop/src/ui/static/zeitbudget.test.ts` (nur Frontend-Testdateien) und `tests/release/workflows.test.mjs`
(nur `.github/workflows/*.yml`) halten keine Skripte unter `scripts/ci/` fest – nichts nachgezogen.

**Lauf über das Skript** (`ai037-rel`, Mini unter `heavy.lock`, 02.12. 07:04–07:11): vorher `df -g` 47 GB frei (zuvor eigene
doppelte Debug-Programme mit `prune-dup-exes.py` entfernt, 7,7 GiB; kein cargo im Baum aktiv); `bash -n` 0; `--list` 0 (Ausgabe
der Argumente); Skript **Exit 0** – Schwellwertänderung **1,079 s** (`config.set` 0,003 s, Spalten + erste Seite 0,069 s,
Filterzähler 1,006 s), 1 bestanden. `target/release` (3 GB) danach entfernt, 103 GB frei.

## Läufe (vor der Entscheidung)

| Lauf | Zeit (Mini) | Schritte | Ergebnis |
|---|---|---|---|
| `ai037-m1` | 02.12. 06:11–06:21 | fmt, clippy `-p os-app --tests`, Dev ×3, Release ×3 | fmt rot (Umbrüche im neuen Test), clippy 0; alle sechs Läufe brachen an einer falsch gelesenen Zählerform im Test ab (vor der Messung) – Hilfsfunktion `count` berichtigt |
| `ai037-m2` | 02.12. 06:27–06:30 | fmt, clippy, Dev ×3, Release ×3 | fmt 0, clippy 0; Werte oben (Test rot an der 3-s-Grenze, alle übrigen Prüfungen grün) |

`df -g /Volumes/osbuild` vor dem Release-Bau 59 GB frei; `target/release` (≈ 3 GB) nach der Messung entfernt, danach 58 GB frei.

## K2-92 – Dateien

| Datei | Art |
|---|---|
| `crates/os-app/tests/ai037_zeitbudget.rs` | neu (Ergebnistest + Zeitbudget-Test) |
| `crates/os-analyze/src/views/facts.rs` | geändert (Signatur der Tab-Stücke ohne `ai.thresholds`) |
| `crates/os-analyze/src/tabs/ai_decisions.rs` | geändert (direkter Leseweg, `stored_once`; Gleichheitstests) |
| `docs/spec/08-ai.md` | ein Satz am Kriterium AI-037 (Auftrag des Orchestrators) |
| `scripts/ci/zeitbudget-release.sh` | neu (Zeitbudgets im Release-Profil, Mini-Gate) |
| `.github/workflows/ci.yml`, `crates/os-loadtest/**`, übrige `scripts/ci/**` | nicht geändert |
| `docs/plan/M4-reports/fix-ai037-zeitbudget.md` | neu (Bericht) |

**PAKET FERTIG** – Zeitbudget AI-037 im Release-Profil erfüllt (1,07–1,08 s, über das Skript 1,079 s, Grenze 3 s unverändert),
Ergebnisse unverändert (Gleichheitstests, D02a-Tests und -Abnahmetests grün), Nachweis im Mini-Gate über
`scripts/ci/zeitbudget-release.sh`.

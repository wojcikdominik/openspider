# Unabhängige Abnahme K4-73 (fix-k4-73-tests)

Zweig `fix/k4-73-tests` (von `int/w6e-1201`, Kopf 2fd56b7c). Testagent ohne Bauer-Kontext: Erwartungen nur aus
`docs/spec/08-ai.md` – AI-032 „Nachtrag 01.12.2026 (Klärung K4-73 …) – nicht erhobene Opt-in-Felder werden weggelassen“
samt Kriterien und „Auslegung aus dem Bau“, das angepasste K4-26-Kriterium, Nachtrag K4-62 (Pflichtfelder), AI-050 und
AI-012 „Nachtrag 01.12.2026 … der Voranschlag schreibt nichts“. Bericht und Tests des Bauers wurden nicht gelesen.

## Urteil

**Abgenommen.** Alle 15 eigenen Tests sind grün; zwei Gegenproben am Produkt machen die passenden Tests rot.

## Tests

- `crates/os-ai/tests/acceptance_k4_73.rs`: Laufrahmen `os_ai::run` (`estimate_decisions`, `run_decisions`), 8 Tests,
  gespeicherte Eingaben der Fixture-Site (22 von 25 Seiten in S), ai-mock.
- `crates/os-app/tests/acceptance_k4_73_app.rs`: App mit echtem Crawl (`crawl.start`), automatischer Ausführung,
  `ai.costEstimate`, `ai.decisionsRun`, 7 Tests. Testschlüssel nur im `MemorySecretStore` der d05-Hilfen.

„Inhalt der KI-Tabellen“ heißt hier: alle Tabellen `ai…` und `crawl_meta`, Zeile für Zeile als Text (`quote()`) vorher und
nachher verglichen.

| Kriterium (Spec) | Test(s) | Ergebnis |
|---|---|---|
| K4-73 Kr. 1: Standardprofil, `page-type` → 22 Ergebnisse, 22 Requests, kein `structured_data_types`, Voranschlag 22 ausführbar | os-ai `standard_profile_page_type_runs_on_all_22_without_the_field`; App `auto_run_in_the_standard_profile_gives_22_results_without_the_field` (während des Crawls), `after_the_crawl_estimate_equals_run_writes_nothing_and_rerun_matches` (nach dem Crawl) | grün |
| Kr. 1, Gegenprobe zum Weglassen: Seite **mit** JSON-LD, Extraktion aus → Feld fehlt trotzdem (während und nach dem Crawl) | App `standard_profile_omits_the_field_even_for_a_page_with_json_ld_during_and_after` | grün |
| K4-73 Kr. 2: Extraktion an → Feld wird gesendet (kommagetrennt, AI-050) | os-ai `extraction_on_sends_the_types_and_an_empty_list_runs_without_the_field`; App `extraction_on_sends_the_types_and_the_page_without_data_runs_without_the_field` | grün |
| K4-26 (Fassung 01.12.): Extraktion an, Seite ohne strukturierte Daten (leere Liste) → Frage läuft (ohne Feld) | dieselben zwei Tests (Startseite der Felder-Site bzw. 21 Seiten der Fixture-Site) | grün |
| K4-73 Kr. 3: Pflichtfeld `structured_data_types` im Standardprofil → `Skipped (input unavailable)` für alle, kein Request | os-ai `required_field_in_the_standard_profile_is_input_unavailable_without_request`; App `required_field_in_the_standard_profile_is_input_unavailable_without_request` (automatisch während des Crawls, danach Voranschlag 0 Requests und Lauf ohne Request) | grün |
| Pflichtfeld mit Extraktion an: Typen vorhanden → läuft; leere Liste → `Skipped (empty input)` (K4-62), nicht `input unavailable` | os-ai `required_field_with_extraction_on_runs_or_is_empty_input` | grün |
| K4-73 Kr. 4: einziges Feld `structured_data_types` → `Skipped (empty input)`, nichts gesendet | os-ai `only_field_in_the_standard_profile_is_empty_input`; App `only_field_in_the_standard_profile_is_empty_input` (automatisch) | grün |
| Auslegung aus dem Bau: Seite ganz ohne Eingaben → `Skipped (input unavailable)`; `page_text` unverändert Punkt (3) | os-ai `page_without_any_inputs_stays_input_unavailable_and_page_text_is_unchanged` | grün |
| Vorhandene `Skipped (input unavailable)` werden nicht nachträglich umgestellt; Voranschlag = Lauf (19) | os-ai `existing_input_unavailable_entries_are_not_switched_and_the_estimate_matches`; App `old_input_unavailable_entries_stay_and_the_estimate_matches_the_run` (Datei geschlossen, Einträge gesetzt, über `crawl.open` wieder geöffnet) | grün |
| AI-012 Nachtrag 01.12.: Voranschlag schreibt nichts (KI-Tabellen vorher = nachher) | in allen Voranschlags-Tests oben, App und os-ai | grün |
| AI-012: Voranschlag = Lauf (Requests am Mock) | alle Tests mit Voranschlag; erneuter Lauf über eine Datei mit Ergebnissen für die Auswahl offen/alle/fehlgeschlagen (os-ai `rerun_over_a_file_with_results_estimate_equals_run_and_writes_nothing`) und offen (App) | grün |
| Standardprofil = Extraktion aus (Vorbedingung, K4-26) | App `auto_run_…` (Assertion auf `CrawlConfig::default()`) | grün |

## Gegenproben (Mac mini, lokal, nicht committet, danach zurückgesetzt)

1. `crates/os-ai/src/run/items.rs`, `structured_data_types_unavailable`: nur noch `page.structured_data_types.is_none()`
   (Verhalten vor K4-73). Ergebnis (`k4-73-tests-run2.log`): os-ai 5 rot / 3 grün (Exit 101), App 5 rot / 2 grün
   (Exit 101). Rot: alle Standardprofil-, Nur-Feld-, Altbestand- und Wiederholungstests; grün blieben die
   Pflichtfeld-Tests und die Tests mit Extraktion an – wie erwartet.
2. Dieselbe Funktion ohne Prüfung von `required` (nur `!page.has_page_inputs()`). Ergebnis (`k4-73-tests-run3.log`):
   os-ai 1 rot (Pflichtfeld im Standardprofil, Exit 101), App Pflichtfeld-Test rot (Exit 101).

Danach wurde die Datei auf dem Mini aus dem Worktree zurückgespielt; `shasum` gleich mit dem Stand im Worktree
(f817876d…), keine `GEGENPROBE`-Marke mehr.

## Befunde

Keine.

## Unklarheiten der Spec

1. **Kriterium 2 auf der Fixture-Site nicht prüfbar:** „Derselbe Crawl mit eingeschalteter Extraktion → der gesendete
   Inhalt enthält `structured_data_types` wie bisher“. Keine der 25 Seiten von `tests/fixtures/ai/site/` hat strukturierte
   Daten (`fields.html` liegt im Ordner, ist aber nicht verlinkt und nicht im Manifest). Mit Extraktion an bekommt dort
   jede Seite eine leere Liste, und das Feld wird nach K4-26 weggelassen. Geprüft wurde deshalb auf der Felder-Site
   (Startseite + `fields.html`, Hilfe `fields_site` aus d05) und im Kern mit gesetzter Typenliste. Vorschlag: das
   Kriterium auf diese Site beziehen oder eine Fixture-Seite mit JSON-LD in die Site aufnehmen.
2. **„Zählt sie nicht als ausführbar“ (AI-012 Nachtrag, Pflichtfeld-Fall):** Offen ist, ob `Items` diese Einträge nicht
   enthält oder ob die Zeile `Executable = nein` zeigt. Die Tests verlangen „Requests = 0“ und „`Items` = 0 oder nicht
   ausführbar“. Welche Variante gebaut ist, wurde nicht festgehalten.
3. **„Werden nicht nachträglich umgestellt“ bei „Neu analysieren“ (Auswahl alle):** Geprüft ist nur die Auswahl „offen“.
   Die Spec sagt nicht, ob „alle“ einen alten `Skipped (input unavailable)`-Eintrag ohne Pflichtfeld neu bewertet.
4. **Auswahl „alle“ in der App:** AI-012 (Nachtrag 01.12.) nennt den Voranschlag „für jede Auswahl (offen,
   fehlgeschlagen, alle)“. `AiRunSelection` der App kennt `open`, `failed`, `budgetExceeded` und `refusals`, aber nicht
   „alle“. Das liegt außerhalb von K4-73 und ist nur ein Hinweis; über die App deshalb nur „offen“ geprüft, „alle“ im Kern.

## Nicht geprüft

- CLI und MCP-Werkzeuge (nur App und Kern).
- Microdata und RDFa (nur JSON-LD eingeschaltet).
- Quelle „abgeleitet aus `page_html`“ (`InputSource::Derived`) und Rendering-Modus beim Weglassen.
- Fortsetzen eines unterbrochenen Crawls mit automatischer Ausführung.
- Andere Anbieter als die Decisions API (Fallback-Weg) und die Darstellung im Dialog (UI).

## Läufe (Mac mini, `/Volumes/osbuild/openspider/wt/ai-d03`, unter `heavy.lock`; Platte vorher 79 GB frei)

| Lauf | Log | Schritte | Zeit (`date`) | Exit |
|---|---|---|---|---|
| 1 | `k4-73-tests-run1.log` | `cargo fmt --all --check` | 12:20:27 – 12:22:36 | 0 |
| | | `cargo test --locked -p os-ai --test acceptance_k4_73 -- --skip zeitbudget::` (8 passed) | | 0 |
| | | `cargo test --locked -p os-app --test acceptance_k4_73_app` (7 passed) | | 0 |
| | | `cargo clippy --locked -p os-ai -p os-app --all-targets -- -D warnings` | | 0 |
| 2 | `k4-73-tests-run2.log` | Gegenprobe 1: os-ai (5 failed), os-app (5 failed) | 12:22:48 – 12:23:53 | 101 / 101 |
| 3 | `k4-73-tests-run3.log` | Gegenprobe 2: os-ai (1 failed), os-app Filter `required` (1 failed) | 12:24:33 – 12:25:23 | 101 / 101 |
